//! A household's fiscal year: its calendar, its configuration and its state
//! (`docs/sheets/gemini.md` §2.3).

use oeconomicae_time::FiscalYear;

use crate::ModelError;
use crate::config::{Configuration, Settlement};
use crate::ids::HouseholdId;
use crate::ops::{Entry, Transfer};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum YearState {
    /// Sections, accounts, cycles and templates can be changed; nothing is entered yet.
    Configuring,
    /// The configuration is frozen; entries are recorded.
    Operating,
    Closed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FiscalYearBook {
    household: HouseholdId,
    calendar: FiscalYear,
    config: Configuration,
    state: YearState,
}

impl FiscalYearBook {
    /// A new fiscal year in `Configuring` state.
    pub fn configuring(
        household: HouseholdId,
        calendar: FiscalYear,
        config: Configuration,
    ) -> Self {
        Self {
            household,
            calendar,
            config,
            state: YearState::Configuring,
        }
    }

    pub const fn household(&self) -> HouseholdId {
        self.household
    }

    pub const fn calendar(&self) -> &FiscalYear {
        &self.calendar
    }

    pub const fn config(&self) -> &Configuration {
        &self.config
    }

    pub const fn state(&self) -> YearState {
        self.state
    }

    /// Mutable configuration, only while configuring.
    pub fn config_mut(&mut self) -> Result<&mut Configuration, ModelError> {
        self.require(YearState::Configuring, "change the configuration")?;
        Ok(&mut self.config)
    }

    /// Replaces the cycles, only while configuring.
    pub fn set_calendar(&mut self, calendar: FiscalYear) -> Result<(), ModelError> {
        self.require(YearState::Configuring, "change the cycles")?;
        self.calendar = calendar;
        Ok(())
    }

    /// Validates the configuration and freezes it for the rest of the year.
    pub fn start(&mut self) -> Result<(), ModelError> {
        self.require(YearState::Configuring, "start the year")?;
        self.config.validate()?;
        self.state = YearState::Operating;
        Ok(())
    }

    pub fn close(&mut self) -> Result<(), ModelError> {
        self.require(YearState::Operating, "close the year")?;
        self.state = YearState::Closed;
        Ok(())
    }

    /// The next fiscal year, in `Configuring` state, with a copy of this configuration to adjust.
    /// Its first cycle must start the day after this year's last cycle ends. This year is not
    /// changed.
    pub fn copy_for_next(&self, calendar: FiscalYear) -> Result<Self, ModelError> {
        let expected = match self.calendar.end() {
            Some(end) => Some(end.succ()?),
            None => None,
        };
        if calendar.start() != expected || calendar.label() <= self.calendar.label() {
            return Err(ModelError::YearsNotContiguous);
        }
        Ok(Self::configuring(
            self.household,
            calendar,
            self.config.clone(),
        ))
    }

    /// Checks an entry against the configuration and calendar before it is recorded. Its date is
    /// in the year, or for a card purchase also in the lead-in before it (paid in this year).
    pub fn check_entry(&self, entry: &Entry) -> Result<(), ModelError> {
        self.require(YearState::Operating, "record entries")?;
        let section = self
            .config
            .section(entry.section)
            .ok_or(ModelError::UnknownSection(entry.section))?;
        let card_section = section.settlement == Settlement::OnStatementPayment;
        // A card purchase from the lead-in is paid, and so recorded, in this year.
        let lead_in_card = card_section && self.calendar.in_lead_in(entry.date);
        if !self.calendar.contains(entry.date) && !lead_in_card {
            return Err(ModelError::DateOutsideYear(entry.date));
        }
        if !section.direction.allows(entry.flow) {
            return Err(ModelError::FlowNotAllowed(section.id));
        }
        self.config.same_currency(entry.planned)?;
        if entry.statement.is_some() && !card_section {
            return Err(ModelError::StatementOnNonCardSection(section.id));
        }
        if entry.installment.is_some() && !section.installments_allowed {
            return Err(ModelError::InstallmentsNotAllowed(section.id));
        }
        Ok(())
    }

    /// Checks a transfer against the configuration and calendar before it is recorded.
    pub fn check_transfer(&self, transfer: &Transfer) -> Result<(), ModelError> {
        self.require(YearState::Operating, "record transfers")?;
        if !self.calendar.contains(transfer.date()) {
            return Err(ModelError::DateOutsideYear(transfer.date()));
        }
        for account in [transfer.from(), transfer.to()] {
            self.config
                .account(account)
                .ok_or(ModelError::UnknownAccount(account))?;
        }
        self.config.same_currency(transfer.amount())
    }

    fn require(&self, state: YearState, action: &'static str) -> Result<(), ModelError> {
        if self.state == state {
            Ok(())
        } else {
            Err(ModelError::WrongYearState {
                state: self.state,
                action,
            })
        }
    }
}
