#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unimplemented,
    clippy::todo,
    clippy::unreachable
)]

use std::fmt;

use oeconomicae_money::{CurrencyCode, Money, MoneyError};
use oeconomicae_time::CivilDate;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct AccountId(pub u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccountKind {
    Asset,
    Liability,
    Income,
    Expense,
    Equity,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Account {
    pub id: AccountId,
    pub name: String,
    pub kind: AccountKind,
    pub currency: CurrencyCode,
    pub locked: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Split {
    pub account_id: AccountId,
    pub amount: Money,
    pub memo: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModelError {
    TooFewSplits,
    UnbalancedTransaction { net_minor: i128 },
    Money(MoneyError),
}

impl fmt::Display for ModelError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooFewSplits => write!(f, "transaction requires at least two splits"),
            Self::UnbalancedTransaction { net_minor } => {
                write!(f, "transaction splits do not sum to zero (net={net_minor})")
            }
            Self::Money(err) => write!(f, "{err}"),
        }
    }
}

impl std::error::Error for ModelError {}

impl From<MoneyError> for ModelError {
    fn from(value: MoneyError) -> Self {
        Self::Money(value)
    }
}

/// Double-entry transaction whose splits are guaranteed to sum to zero.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Transaction {
    pub date: CivilDate,
    pub description: String,
    pub splits: Vec<Split>,
}

impl Transaction {
    pub fn try_new(
        date: CivilDate,
        description: impl Into<String>,
        splits: Vec<Split>,
    ) -> Result<Self, ModelError> {
        let Some(first) = splits.first() else {
            return Err(ModelError::TooFewSplits);
        };
        if splits.len() < 2 {
            return Err(ModelError::TooFewSplits);
        }

        let mut total = Money::zero(first.amount.currency());
        for split in &splits {
            total = total.checked_add(split.amount)?;
        }
        if !total.is_zero() {
            return Err(ModelError::UnbalancedTransaction {
                net_minor: total.minor(),
            });
        }

        Ok(Self {
            date,
            description: description.into(),
            splits,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_balanced_transaction_and_rejects_unbalanced() {
        let brl = CurrencyCode::new("BRL", 2).unwrap();
        let date = CivilDate::new(2026, 11, 17).unwrap();

        let balanced = Transaction::try_new(
            date,
            "Supermercado",
            vec![
                Split {
                    account_id: AccountId(1),
                    amount: Money::new(-12_550, brl),
                    memo: String::new(),
                },
                Split {
                    account_id: AccountId(2),
                    amount: Money::new(12_550, brl),
                    memo: String::new(),
                },
            ],
        );
        assert!(balanced.is_ok());

        let unbalanced = Transaction::try_new(
            date,
            "Erro",
            vec![
                Split {
                    account_id: AccountId(1),
                    amount: Money::new(-12_550, brl),
                    memo: String::new(),
                },
                Split {
                    account_id: AccountId(2),
                    amount: Money::new(12_500, brl),
                    memo: String::new(),
                },
            ],
        );
        assert_eq!(
            unbalanced,
            Err(ModelError::UnbalancedTransaction { net_minor: -50 })
        );
    }
}
