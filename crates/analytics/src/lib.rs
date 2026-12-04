#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unimplemented,
    clippy::todo,
    clippy::unreachable
)]

//! Numbers computed from a fiscal year and its records: money-account balances, budget status
//! per section and cycle, the cycle view's totals and the reports (`docs/architecture.md` ›
//! Settlement and balances, Cycle view, Reports) and each account's movements. Nothing here is stored; everything is
//! recomputed from the records.

mod account;
mod cycle;
mod report;

use std::fmt;

use oeconomicae_model::{
    AccountId, Adjustment, Budget, Entry, FiscalYearBook, ModelError, SectionId, Settlement,
    Statement, StatementId, Transfer,
};
use oeconomicae_money::{Money, MoneyError};
use oeconomicae_time::CivilDate;

pub use account::{Movement, MovementKind, movements};
pub use cycle::{Column, CycleTotals, Reserve, SubsheetTotal, cycle_totals};
pub use report::{
    BalanceHistory, ItemReport, Period, Report, SectionReport, Totals, balance_history, report,
};

/// The records of one fiscal year, as loaded from storage.
#[derive(Debug, Clone, Copy, Default)]
pub struct Records<'a> {
    pub entries: &'a [Entry],
    pub transfers: &'a [Transfer],
    pub adjustments: &'a [Adjustment],
    pub budgets: &'a [Budget],
    pub statements: &'a [Statement],
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AnalyticsError {
    Model(ModelError),
    Money(MoneyError),
    UnknownAccount(AccountId),
    UnknownStatement(StatementId),
    CycleOutOfRange(usize),
}

impl fmt::Display for AnalyticsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Model(err) => write!(f, "{err}"),
            Self::Money(err) => write!(f, "{err}"),
            Self::UnknownAccount(id) => write!(f, "unknown account {id}"),
            Self::UnknownStatement(id) => write!(f, "unknown statement {id}"),
            Self::CycleOutOfRange(index) => write!(f, "no cycle number {index} in this year"),
        }
    }
}

impl std::error::Error for AnalyticsError {}

impl From<ModelError> for AnalyticsError {
    fn from(value: ModelError) -> Self {
        Self::Model(value)
    }
}

impl From<MoneyError> for AnalyticsError {
    fn from(value: MoneyError) -> Self {
        Self::Money(value)
    }
}

/// Balance of a money account at the end of `as_of`: opening balance plus entries settled into
/// it, transfers and adjustments up to that date. Planned amounts never count. A card's balance
/// is its opening balance: card entries settle into the account the card is paid from.
pub fn balance(
    year: &FiscalYearBook,
    records: &Records<'_>,
    account: AccountId,
    as_of: CivilDate,
) -> Result<Money, AnalyticsError> {
    let config = year.config();
    let mut total = config
        .account(account)
        .ok_or(AnalyticsError::UnknownAccount(account))?
        .opening_balance;
    for entry in records.entries {
        let Some(settled) = entry.settled() else {
            continue;
        };
        if settled.date <= as_of && config.settles_into(entry.section)? == account {
            total = total.checked_add(entry.flow.signed(settled.amount)?)?;
        }
    }
    for transfer in records.transfers {
        if transfer.date() > as_of {
            continue;
        }
        if transfer.from() == account {
            total = total.checked_sub(transfer.amount())?;
        }
        if transfer.to() == account {
            total = total.checked_add(transfer.amount())?;
        }
    }
    for adjustment in records.adjustments {
        if adjustment.account() == account && adjustment.date() <= as_of {
            total = total.checked_add(adjustment.amount())?;
        }
    }
    Ok(total)
}

/// The cycle whose budget and totals an entry counts in. For card sections that is the cycle in
/// which its statement is paid (the statement's due date); a purchase not yet on a statement
/// counts in the cycle after the purchase (the open statement). `None` when that cycle is
/// outside the fiscal year.
pub fn entry_cycle(
    year: &FiscalYearBook,
    records: &Records<'_>,
    entry: &Entry,
) -> Result<Option<usize>, AnalyticsError> {
    let section = year
        .config()
        .section(entry.section)
        .ok_or(ModelError::UnknownSection(entry.section))?;
    if section.settlement != Settlement::OnStatementPayment {
        return Ok(year.calendar().cycle_index_of(entry.date));
    }
    match entry.statement {
        Some(id) => {
            let statement = records
                .statements
                .iter()
                .find(|s| s.id() == id)
                .ok_or(AnalyticsError::UnknownStatement(id))?;
            Ok(year.calendar().cycle_index_of(statement.due()))
        }
        None => Ok(budget_cycle_for(year, entry.section, entry.date)?),
    }
}

/// The cycle whose budget a new entry dated `date` in `section` counts against: the date's own
/// cycle, or for a card section the next one (the open statement). A card purchase from the
/// lead-in before the year counts in its first cycle; one from the last cycle, in the next
/// year's first (`None` here).
pub fn budget_cycle_for(
    year: &FiscalYearBook,
    section: SectionId,
    date: CivilDate,
) -> Result<Option<usize>, ModelError> {
    let section = year
        .config()
        .section(section)
        .ok_or(ModelError::UnknownSection(section))?;
    let card = section.settlement == Settlement::OnStatementPayment;
    let Some(index) = year.calendar().cycle_index_of(date) else {
        return Ok((card && year.calendar().in_lead_in(date)).then_some(0));
    };
    if !card {
        return Ok(Some(index));
    }
    let next = index.saturating_add(1);
    Ok((next < year.calendar().cycles().len()).then_some(next))
}

/// A section's budget in one cycle and how much of it is used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BudgetStatus {
    pub budget: Money,
    /// Net outflow counted against the budget (settled amount, or planned while unsettled).
    pub spent: Money,
    /// `budget − spent`; negative when overspent (shown as an alert inside the section).
    pub remaining: Money,
    /// `max(0, remaining)`: what the cycle view still reserves for the section.
    pub reserve: Money,
}

/// Budget status of `section` in cycle `cycle`; `None` when the section has no budget.
pub fn budget_status(
    year: &FiscalYearBook,
    records: &Records<'_>,
    section: SectionId,
    cycle: usize,
) -> Result<Option<BudgetStatus>, AnalyticsError> {
    let cycle_start = year
        .calendar()
        .cycles()
        .get(cycle)
        .ok_or(AnalyticsError::CycleOutOfRange(cycle))?
        .start();
    let config = year.config();
    let default = config
        .section(section)
        .ok_or(ModelError::UnknownSection(section))?
        .budget;
    let override_ = records
        .budgets
        .iter()
        .find(|b| b.section() == section && b.cycle_start() == cycle_start)
        .map(|b| b.amount());
    let Some(budget) = override_.or(default) else {
        return Ok(None);
    };
    let spent = section_net_outflow(year, records, section, cycle, Amount::Effective)?;
    let remaining = budget.checked_sub(spent)?;
    let reserve = if remaining.minor() > 0 {
        remaining
    } else {
        Money::zero(remaining.currency())
    };
    Ok(Some(BudgetStatus {
        budget,
        spent,
        remaining,
        reserve,
    }))
}

/// Which amount of an entry to count.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Amount {
    /// The settled amount once settled, the planned amount before.
    Effective,
    /// Only settled amounts.
    Settled,
}

/// Net outflow (outflows minus inflows) of a section's entries that count in `cycle`.
pub(crate) fn section_net_outflow(
    year: &FiscalYearBook,
    records: &Records<'_>,
    section: SectionId,
    cycle: usize,
    amount: Amount,
) -> Result<Money, AnalyticsError> {
    let mut total = Money::zero(year.config().currency);
    for entry in records.entries.iter().filter(|e| e.section == section) {
        if entry_cycle(year, records, entry)? != Some(cycle) {
            continue;
        }
        let Some(value) = pick(entry, amount) else {
            continue;
        };
        total = total.checked_sub(entry.flow.signed(value)?)?;
    }
    Ok(total)
}

pub(crate) fn pick(entry: &Entry, amount: Amount) -> Option<Money> {
    match (amount, entry.settled()) {
        (_, Some(settled)) => Some(settled.amount),
        (Amount::Effective, None) => Some(entry.planned),
        (Amount::Settled, None) => None,
    }
}
