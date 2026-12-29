use oeconomicae_model::{AccountId, Entry, FiscalYearBook, Settlement, Statement};
use oeconomicae_money::Money;

use crate::{Amount, AnalyticsError, Records, pick};

/// A card's statement for one cycle and what it pays.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CardStatement {
    /// The card's statement paid in the cycle, once opened.
    pub statement: Option<Statement>,
    /// The card's purchases and parcels of the cycle, by date: on the statement, or waiting for
    /// it to be opened.
    pub items: Vec<Entry>,
    /// Purchases minus refunds (settled amounts once paid, planned before).
    pub total: Money,
    /// The same, for the items already checked.
    pub checked: Money,
    pub checked_count: usize,
}

/// `card`'s statement paid in cycle `cycle`.
pub fn card_statement(
    year: &FiscalYearBook,
    records: &Records<'_>,
    card: AccountId,
    cycle: usize,
) -> Result<CardStatement, AnalyticsError> {
    let config = year.config();
    let mut items: Vec<Entry> = records
        .entries
        .iter()
        .filter(|entry| {
            entry.cycle == cycle
                && config.section(entry.section).is_some_and(|s| {
                    s.means == card && s.settlement == Settlement::OnStatementPayment
                })
        })
        .cloned()
        .collect();
    items.sort_by_key(|e| (e.date, e.id));
    let zero = Money::zero(config.currency);
    Ok(CardStatement {
        statement: records
            .statements
            .iter()
            .find(|s| s.card() == card && s.cycle() == cycle)
            .copied(),
        total: statement_total(zero, &items)?,
        checked: statement_total(zero, items.iter().filter(|e| e.checked))?,
        checked_count: items.iter().filter(|e| e.checked).count(),
        items,
    })
}

/// What `entry` adds to its card statement: the settled amount once paid, the planned one
/// before; negative for a refund.
pub fn statement_amount(entry: &Entry) -> Result<Money, AnalyticsError> {
    let amount = pick(entry, Amount::Effective).unwrap_or(entry.planned);
    Ok(entry.flow.signed(amount)?.checked_neg()?)
}

/// `start` plus what `entries` add to their card statement.
pub fn statement_total<'a>(
    start: Money,
    entries: impl IntoIterator<Item = &'a Entry>,
) -> Result<Money, AnalyticsError> {
    entries.into_iter().try_fold(start, |total, entry| {
        Ok(total.checked_add(statement_amount(entry)?)?)
    })
}
