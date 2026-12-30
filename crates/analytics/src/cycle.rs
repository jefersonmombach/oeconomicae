//! Totals of the cycle view for one checking account (`docs/architecture.md` › Cycle view).

use oeconomicae_model::{AccountId, FiscalYearBook, Flow, SectionDisplay, SectionId};
use oeconomicae_money::Money;

use crate::{Amount, AnalyticsError, Records, budget_status, pick, section_net_outflow};

/// Inflows and outflows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Column {
    pub inflow: Money,
    pub outflow: Money,
}

impl Column {
    pub(crate) fn zero(currency: oeconomicae_money::CurrencyCode) -> Self {
        Self {
            inflow: Money::zero(currency),
            outflow: Money::zero(currency),
        }
    }

    pub(crate) fn add(&mut self, flow: Flow, amount: Money) -> Result<(), AnalyticsError> {
        match flow {
            Flow::In => self.inflow = self.inflow.checked_add(amount)?,
            Flow::Out => self.outflow = self.outflow.checked_add(amount)?,
        }
        Ok(())
    }

    pub(crate) fn add_column(&mut self, other: Self) -> Result<(), AnalyticsError> {
        self.inflow = self.inflow.checked_add(other.inflow)?;
        self.outflow = self.outflow.checked_add(other.outflow)?;
        Ok(())
    }

    fn net(self) -> Result<Money, AnalyticsError> {
        Ok(self.inflow.checked_sub(self.outflow)?)
    }
}

/// A sub-sheet section, shown in the Principal block by its net outflow.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SubsheetTotal {
    pub section: SectionId,
    pub planned: Money,
    pub actual: Money,
}

/// What a section with a budget still reserves in the planned column.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reserve {
    pub section: SectionId,
    pub amount: Money,
}

/// The numbers of one cycle of the cycle view, for one checking account.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CycleTotals {
    pub account: AccountId,
    pub cycle: usize,
    /// Closing of the previous cycle (opening balance for the first).
    pub carried_planned: Money,
    pub carried_actual: Money,
    /// Principal-rows entries: planned column uses the settled amount once settled.
    pub principal_planned: Column,
    pub principal_actual: Column,
    /// Transfers in and out of the account in the cycle; they count in both columns.
    pub transfers: Column,
    pub subsheets: Vec<SubsheetTotal>,
    pub reserves: Vec<Reserve>,
    /// Adjustments of the cycle (actual column only).
    pub adjustments: Money,
    /// Everything above, the carried balance as an inflow (negative when the account was
    /// overdrawn); the closing is its inflow minus its outflow.
    pub total_planned: Column,
    pub total_actual: Column,
    pub closing_planned: Money,
    pub closing_actual: Money,
}

/// Cycle-view totals of `cycle` for `account`. Earlier cycles are computed to carry the balance.
pub fn cycle_totals(
    year: &FiscalYearBook,
    records: &Records<'_>,
    account: AccountId,
    cycle: usize,
) -> Result<CycleTotals, AnalyticsError> {
    if cycle >= year.calendar().cycles().len() {
        return Err(AnalyticsError::CycleOutOfRange(cycle));
    }
    let opening = year
        .config()
        .account(account)
        .ok_or(AnalyticsError::UnknownAccount(account))?
        .opening_balance;
    let mut carried = (opening, opening);
    let mut totals = None;
    for index in 0..=cycle {
        let current = one_cycle(year, records, account, index, carried)?;
        carried = (current.closing_planned, current.closing_actual);
        totals = Some(current);
    }
    totals.ok_or(AnalyticsError::CycleOutOfRange(cycle))
}

fn one_cycle(
    year: &FiscalYearBook,
    records: &Records<'_>,
    account: AccountId,
    cycle: usize,
    (carried_planned, carried_actual): (Money, Money),
) -> Result<CycleTotals, AnalyticsError> {
    let config = year.config();
    let currency = config.currency;

    let mut principal_planned = Column::zero(currency);
    let mut principal_actual = Column::zero(currency);
    let mut subsheets = Vec::new();
    let mut reserves = Vec::new();
    let mut sections: Vec<_> = config.sections.iter().collect();
    sections.sort_by_key(|s| s.order);
    for section in sections {
        if config.settles_into(section.id)? != account {
            continue;
        }
        match section.display {
            SectionDisplay::PrincipalRows => {
                for entry in records.entries.iter().filter(|e| e.section == section.id) {
                    if entry.cycle != cycle {
                        continue;
                    }
                    if let Some(amount) = pick(entry, Amount::Effective) {
                        principal_planned.add(entry.flow, amount)?;
                    }
                    if let Some(amount) = pick(entry, Amount::Settled) {
                        principal_actual.add(entry.flow, amount)?;
                    }
                }
            }
            SectionDisplay::Subsheet => {
                subsheets.push(SubsheetTotal {
                    section: section.id,
                    planned: section_net_outflow(
                        year,
                        records,
                        section.id,
                        cycle,
                        Amount::Effective,
                    )?,
                    actual: section_net_outflow(year, records, section.id, cycle, Amount::Settled)?,
                });
            }
        }
        if let Some(status) = budget_status(year, records, section.id, cycle)? {
            reserves.push(Reserve {
                section: section.id,
                amount: status.reserve,
            });
        }
    }

    let mut transfers = Column::zero(currency);
    for transfer in records.transfers.iter().filter(|t| t.cycle() == cycle) {
        if transfer.to() == account {
            transfers.add(Flow::In, transfer.amount())?;
        }
        if transfer.from() == account {
            transfers.add(Flow::Out, transfer.amount())?;
        }
    }

    let mut adjustments = Money::zero(currency);
    for adjustment in records
        .adjustments
        .iter()
        .filter(|a| a.account() == account && a.cycle() == cycle)
    {
        adjustments = adjustments.checked_add(adjustment.amount())?;
    }

    let mut total_planned = principal_planned;
    total_planned.add(Flow::In, carried_planned)?;
    total_planned.add_column(transfers)?;
    let mut total_actual = principal_actual;
    total_actual.add(Flow::In, carried_actual)?;
    total_actual.add_column(transfers)?;
    for subsheet in &subsheets {
        total_planned.add(Flow::Out, subsheet.planned)?;
        total_actual.add(Flow::Out, subsheet.actual)?;
    }
    for reserve in &reserves {
        total_planned.add(Flow::Out, reserve.amount)?;
    }
    if adjustments.minor() < 0 {
        total_actual.add(Flow::Out, adjustments.checked_neg()?)?;
    } else {
        total_actual.add(Flow::In, adjustments)?;
    }
    let closing_planned = total_planned.net()?;
    let closing_actual = total_actual.net()?;

    Ok(CycleTotals {
        account,
        cycle,
        carried_planned,
        carried_actual,
        principal_planned,
        principal_actual,
        transfers,
        subsheets,
        reserves,
        adjustments,
        total_planned,
        total_actual,
        closing_planned,
        closing_actual,
    })
}
