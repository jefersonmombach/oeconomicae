//! Reports (`docs/sheets/gemini.md` §3.4): the sections and their items as inflows and
//! outflows, for one cycle or the whole fiscal year, and each money account's balance at the end
//! of every cycle. Transfers between the household's own accounts and balance adjustments belong
//! to no section, so they are not inflows or outflows here; they show in the balances.

use std::collections::BTreeMap;

use oeconomicae_model::{AccountId, AccountKind, FiscalYearBook, SectionId};
use oeconomicae_money::{CurrencyCode, Money};

use crate::cycle::Column;
use crate::{Amount, AnalyticsError, Records, balance, entry_cycle, pick};

/// The span a report covers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Period {
    /// One cycle, by its index in the year.
    Cycle(usize),
    /// Every cycle of the year.
    Year,
}

/// Planned and actual totals. Planned counts what is settled at its settled amount and the rest
/// at its planned amount, as the cycle view's planned column does; actual counts only what is
/// settled.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Totals {
    pub planned: Column,
    pub actual: Column,
}

impl Totals {
    fn zero(currency: CurrencyCode) -> Self {
        Self {
            planned: Column::zero(currency),
            actual: Column::zero(currency),
        }
    }

    fn add(&mut self, other: &Self) -> Result<(), AnalyticsError> {
        self.planned.add_column(other.planned)?;
        self.actual.add_column(other.actual)?;
        Ok(())
    }
}

/// The entries of a section with the same description (`Luz` in every cycle, the parcels of
/// one purchase).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemReport {
    pub description: String,
    pub totals: Totals,
}

/// A section's totals and its items, in alphabetical order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SectionReport {
    pub section: SectionId,
    pub totals: Totals,
    pub items: Vec<ItemReport>,
}

/// Every section of the year, in its configured order, and the sum of them all.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    pub period: Period,
    pub sections: Vec<SectionReport>,
    pub totals: Totals,
}

/// The report of `period`. An entry counts in the cycle its totals count in (`entry_cycle`:
/// for card sections, the cycle its statement is paid in), so a report agrees with the cycle
/// view.
pub fn report(
    year: &FiscalYearBook,
    records: &Records<'_>,
    period: Period,
) -> Result<Report, AnalyticsError> {
    let cycles = year.calendar().cycles().len();
    if let Period::Cycle(index) = period
        && index >= cycles
    {
        return Err(AnalyticsError::CycleOutOfRange(index));
    }
    let currency = year.config().currency;
    let mut sections: Vec<_> = year.config().sections.iter().collect();
    sections.sort_by_key(|s| s.order);
    let mut report = Report {
        period,
        sections: Vec::with_capacity(sections.len()),
        totals: Totals::zero(currency),
    };
    for section in sections {
        // Keyed by the description folded to lower case, so `Luz` and `luz ` are one item; the
        // first spelling seen names it.
        let mut items: BTreeMap<String, ItemReport> = BTreeMap::new();
        let mut totals = Totals::zero(currency);
        for entry in records.entries.iter().filter(|e| e.section == section.id) {
            let Some(cycle) = entry_cycle(year, records, entry)? else {
                continue;
            };
            if period != Period::Year && period != Period::Cycle(cycle) {
                continue;
            }
            let mut amounts = Totals::zero(currency);
            if let Some(amount) = pick(entry, Amount::Effective) {
                amounts.planned.add(entry.flow, amount)?;
            }
            if let Some(amount) = pick(entry, Amount::Settled) {
                amounts.actual.add(entry.flow, amount)?;
            }
            let description = entry.description.trim();
            items
                .entry(description.to_lowercase())
                .or_insert_with(|| ItemReport {
                    description: description.to_string(),
                    totals: Totals::zero(currency),
                })
                .totals
                .add(&amounts)?;
            totals.add(&amounts)?;
        }
        report.totals.add(&totals)?;
        report.sections.push(SectionReport {
            section: section.id,
            totals,
            items: items.into_values().collect(),
        });
    }
    Ok(report)
}

/// One money account's balance at the end of each cycle of the year.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BalanceHistory {
    pub account: AccountId,
    pub opening: Money,
    /// The balance at the end of each cycle, in cycle order.
    pub closing: Vec<Money>,
}

/// The balance history of every account that holds money (cards hold none: their purchases
/// count in the account they are paid from), in the configured order.
pub fn balance_history(
    year: &FiscalYearBook,
    records: &Records<'_>,
) -> Result<Vec<BalanceHistory>, AnalyticsError> {
    let mut history = Vec::new();
    for account in &year.config().accounts {
        if matches!(account.kind, AccountKind::Card { .. }) {
            continue;
        }
        let closing = year
            .calendar()
            .cycles()
            .iter()
            .map(|cycle| balance(year, records, account.id, cycle.end()))
            .collect::<Result<Vec<_>, _>>()?;
        history.push(BalanceHistory {
            account: account.id,
            opening: account.opening_balance,
            closing,
        });
    }
    Ok(history)
}
