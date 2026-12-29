//! A household's fiscal year: its calendar, its configuration and its state
//! (`docs/sheets/gemini.md` §2.3).

use oeconomicae_time::{CivilDate, FiscalYear};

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
    /// Reopened by the owner, until its last cycle ends, to adjust the
    /// configuration: entries wait until it resumes, and what the records already use keeps its
    /// behaviour ([`crate::InUse`]). Open cycles change their dates; new ones go after the last.
    Reopened,
    /// Over for good, every cycle closed: nothing changes any more, and it does not reopen.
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

    /// A fiscal year read back in `Reopened` state. Its configuration may be incomplete while
    /// it is being adjusted; [`Self::resume`] checks it.
    pub fn reopened(household: HouseholdId, calendar: FiscalYear, config: Configuration) -> Self {
        Self {
            household,
            calendar,
            config,
            state: YearState::Reopened,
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

    /// Mutable configuration, only while configuring or reopened (where the caller checks the
    /// change against [`crate::InUse`]).
    pub fn config_mut(&mut self) -> Result<&mut Configuration, ModelError> {
        self.require_editable("change the configuration")?;
        Ok(&mut self.config)
    }

    /// Replaces the cycles while configuring. A reopened year keeps every cycle (the first
    /// `cycles().len()` of `calendar` are the same cycles, perhaps with other dates, and keep
    /// their records) and may add new ones after the last; it starts on the same day, the day
    /// after the year before ends (decided by the owner on 2026-12-06). The caller keeps closed
    /// cycles as they are.
    pub fn set_calendar(&mut self, calendar: FiscalYear) -> Result<(), ModelError> {
        self.require_editable("change the cycles")?;
        if self.state == YearState::Reopened
            && (calendar.label() != self.calendar.label()
                || calendar.cycles().len() < self.calendar.cycles().len()
                || calendar.start() != self.calendar.start())
        {
            return Err(ModelError::CyclesFrozen);
        }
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

    /// Reopens an operating year to adjust its configuration, only until its last cycle ends
    /// (`today` is the user's date).
    pub fn reopen(&mut self, today: CivilDate) -> Result<(), ModelError> {
        self.require(YearState::Operating, "reopen the year")?;
        if let Some(end) = self.calendar.end()
            && today > end
        {
            return Err(ModelError::YearOver(end));
        }
        self.state = YearState::Reopened;
        Ok(())
    }

    /// Validates the adjusted configuration and puts a reopened year back in operation.
    pub fn resume(&mut self) -> Result<(), ModelError> {
        self.require(YearState::Reopened, "resume the year")?;
        self.config.validate()?;
        self.state = YearState::Operating;
        Ok(())
    }

    /// Closes an operating year for good, once none of its cycles is open: `open_cycles` is how
    /// many still are (the caller knows which ones closed; the book does not).
    pub fn close(&mut self, open_cycles: usize) -> Result<(), ModelError> {
        self.require(YearState::Operating, "close the year")?;
        if open_cycles > 0 {
            return Err(ModelError::OpenCycles(open_cycles));
        }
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

    /// Checks an entry against the configuration and calendar before it is recorded: its cycle
    /// is one of the year's (its date may be any day).
    pub fn check_entry(&self, entry: &Entry) -> Result<(), ModelError> {
        self.require(YearState::Operating, "record entries")?;
        let section = self
            .config
            .section(entry.section)
            .ok_or(ModelError::UnknownSection(entry.section))?;
        let card_section = section.settlement == Settlement::OnStatementPayment;
        self.check_cycle(entry.cycle)?;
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
        self.check_cycle(transfer.cycle())?;
        for account in [transfer.from(), transfer.to()] {
            self.config
                .account(account)
                .ok_or(ModelError::UnknownAccount(account))?;
        }
        self.config.same_currency(transfer.amount())
    }

    /// Refuses a cycle index the year does not have.
    pub fn check_cycle(&self, cycle: usize) -> Result<(), ModelError> {
        if cycle < self.calendar.cycles().len() {
            Ok(())
        } else {
            Err(ModelError::UnknownCycle(cycle))
        }
    }

    fn require_editable(&self, action: &'static str) -> Result<(), ModelError> {
        match self.state {
            YearState::Configuring | YearState::Reopened => Ok(()),
            state => Err(ModelError::WrongYearState { state, action }),
        }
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
