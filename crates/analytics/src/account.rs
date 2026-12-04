//! What moved a money account's balance, one line per movement, as a bank statement lists them:
//! the account's side of `balance`.

use oeconomicae_model::{AccountId, AccountKind, EntryId, FiscalYearBook, SectionId};
use oeconomicae_money::Money;
use oeconomicae_time::CivilDate;

use crate::{AnalyticsError, Records};

/// What a movement is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MovementKind {
    /// A settled entry, on the day it settled.
    Entry {
        id: EntryId,
        section: SectionId,
        description: String,
    },
    /// Money that came from another of the household's accounts.
    TransferIn { from: AccountId },
    /// Money that went to another of the household's accounts.
    TransferOut { to: AccountId },
    /// A balance correction, with its reason.
    Adjustment { reason: String },
}

/// One movement and the balance right after it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Movement {
    pub date: CivilDate,
    pub kind: MovementKind,
    /// Signed: positive when money came in.
    pub amount: Money,
    pub balance: Money,
}

/// Every movement of `account` in date order (entries, then transfers, then adjustments within a
/// day), each with the balance after it. The last balance up to a date is `balance` on that date.
/// A card has none: its purchases move the account it is paid from.
pub fn movements(
    year: &FiscalYearBook,
    records: &Records<'_>,
    account: AccountId,
) -> Result<Vec<Movement>, AnalyticsError> {
    let config = year.config();
    let money_account = config
        .account(account)
        .ok_or(AnalyticsError::UnknownAccount(account))?;
    if matches!(money_account.kind, AccountKind::Card { .. }) {
        return Ok(Vec::new());
    }
    let mut lines: Vec<(CivilDate, MovementKind, Money)> = Vec::new();
    for entry in records.entries {
        let Some(settled) = entry.settled() else {
            continue;
        };
        if config.settles_into(entry.section)? != account {
            continue;
        }
        lines.push((
            settled.date,
            MovementKind::Entry {
                id: entry.id,
                section: entry.section,
                description: entry.description.clone(),
            },
            entry.flow.signed(settled.amount)?,
        ));
    }
    for transfer in records.transfers {
        if transfer.to() == account {
            lines.push((
                transfer.date(),
                MovementKind::TransferIn {
                    from: transfer.from(),
                },
                transfer.amount(),
            ));
        }
        if transfer.from() == account {
            lines.push((
                transfer.date(),
                MovementKind::TransferOut { to: transfer.to() },
                transfer.amount().checked_neg()?,
            ));
        }
    }
    for adjustment in records.adjustments {
        if adjustment.account() == account {
            lines.push((
                adjustment.date(),
                MovementKind::Adjustment {
                    reason: adjustment.reason().to_string(),
                },
                adjustment.amount(),
            ));
        }
    }
    // Stable: within a day, the order above.
    lines.sort_by_key(|(date, _, _)| *date);
    let mut balance = money_account.opening_balance;
    let mut movements = Vec::with_capacity(lines.len());
    for (date, kind, amount) in lines {
        balance = balance.checked_add(amount)?;
        movements.push(Movement {
            date,
            kind,
            amount,
            balance,
        });
    }
    Ok(movements)
}
