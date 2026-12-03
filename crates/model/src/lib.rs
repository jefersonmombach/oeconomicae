#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unimplemented,
    clippy::todo,
    clippy::unreachable
)]

//! Domain types of Oeconomicae: fiscal-year configuration (money accounts, sections, recurring
//! templates) and operation (entries, transfers, budgets, installments, statements, adjustments).
//! There is no double entry; see `docs/sheets/gemini.md` §2.

mod config;
mod ids;
mod ops;
mod year;

use std::fmt;

use oeconomicae_money::MoneyError;
use oeconomicae_time::{CivilDate, TimeError};

pub use config::{
    AccountKind, Configuration, Direction, MoneyAccount, RecurringTemplate, Section,
    SectionDisplay, Settlement,
};
pub use ids::{
    AccountId, AdjustmentId, CycleId, EntryId, FiscalYearId, HouseholdId, InstallmentPlanId,
    SectionId, StatementId, TemplateId, TransferId, UserId,
};
pub use ops::{
    Adjustment, Budget, Entry, Flow, Installment, InstallmentPlan, Settled, Statement, Transfer,
};
pub use year::{FiscalYearBook, YearState};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModelError {
    Money(MoneyError),
    Time(TimeError),
    /// A required text (named) is empty.
    Empty(&'static str),
    /// An amount (named) that must not be negative is.
    Negative(&'static str),
    /// An amount (named) that must be greater than zero is not.
    NotPositive(&'static str),
    DuplicateId(String),
    UnknownAccount(AccountId),
    UnknownSection(SectionId),
    NoCheckingAccount,
    NoSections,
    InvalidCardDays {
        closing_day: u8,
        due_day: u8,
    },
    /// A section settled on statement payment must move a card.
    SettlementNeedsCard(SectionId),
    /// A section settled on execute or immediately must move a checking account.
    SettlementNeedsChecking(SectionId),
    InstallmentsNeedCard(SectionId),
    /// A card's `paid_from` is missing or is not a checking account.
    CardPaidFromNonChecking(AccountId),
    InstallmentsNotAllowed(SectionId),
    FlowNotAllowed(SectionId),
    StatementOnNonCardSection(SectionId),
    WrongYearState {
        state: YearState,
        action: &'static str,
    },
    YearsNotContiguous,
    DateOutsideYear(CivilDate),
    SameAccountTransfer(AccountId),
    ZeroAdjustment,
    InvalidInstallment {
        number: u16,
        count: u16,
    },
    InstallmentCount(u16),
    DueBeforeClosing {
        closing: CivilDate,
        due: CivilDate,
    },
    AlreadySettled(EntryId),
    StatementAlreadyPaid(StatementId),
}

impl fmt::Display for ModelError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Money(err) => write!(f, "{err}"),
            Self::Time(err) => write!(f, "{err}"),
            Self::Empty(what) => write!(f, "{what} is empty"),
            Self::Negative(what) => write!(f, "{what} cannot be negative"),
            Self::NotPositive(what) => write!(f, "{what} must be greater than zero"),
            Self::DuplicateId(id) => write!(f, "duplicate id {id}"),
            Self::UnknownAccount(id) => write!(f, "unknown account {id}"),
            Self::UnknownSection(id) => write!(f, "unknown section {id}"),
            Self::NoCheckingAccount => write!(f, "the configuration needs a checking account"),
            Self::NoSections => write!(f, "the configuration needs at least one section"),
            Self::InvalidCardDays {
                closing_day,
                due_day,
            } => write!(
                f,
                "card closing day {closing_day} and due day {due_day} must be 1 to 31"
            ),
            Self::SettlementNeedsCard(id) => {
                write!(
                    f,
                    "section {id} settles on statement payment but does not use a card"
                )
            }
            Self::SettlementNeedsChecking(id) => {
                write!(
                    f,
                    "section {id} uses a card but does not settle on statement payment"
                )
            }
            Self::InstallmentsNeedCard(id) => {
                write!(
                    f,
                    "section {id} allows installments but does not use a card"
                )
            }
            Self::CardPaidFromNonChecking(id) => {
                write!(
                    f,
                    "card {id} must be paid from one of the checking accounts"
                )
            }
            Self::InstallmentsNotAllowed(id) => {
                write!(f, "section {id} does not allow installments")
            }
            Self::FlowNotAllowed(id) => write!(f, "section {id} does not accept this flow"),
            Self::StatementOnNonCardSection(id) => {
                write!(
                    f,
                    "section {id} is not a card section and has no statements"
                )
            }
            Self::WrongYearState { state, action } => {
                write!(f, "cannot {action} while the fiscal year is {state:?}")
            }
            Self::YearsNotContiguous => write!(
                f,
                "the next fiscal year must start the day after this one ends"
            ),
            Self::DateOutsideYear(date) => write!(f, "{date} is outside the fiscal year"),
            Self::SameAccountTransfer(id) => {
                write!(
                    f,
                    "a transfer needs two different accounts ({id} on both sides)"
                )
            }
            Self::ZeroAdjustment => write!(f, "an adjustment cannot be zero"),
            Self::InvalidInstallment { number, count } => {
                write!(f, "invalid installment {number}/{count}")
            }
            Self::InstallmentCount(count) => write!(
                f,
                "installment count {count} must be 2 to {}",
                InstallmentPlan::MAX_COUNT
            ),
            Self::DueBeforeClosing { closing, due } => {
                write!(
                    f,
                    "statement due date {due} is before its closing {closing}"
                )
            }
            Self::AlreadySettled(id) => write!(f, "entry {id} is already settled"),
            Self::StatementAlreadyPaid(id) => write!(f, "statement {id} is already paid"),
        }
    }
}

impl std::error::Error for ModelError {}

impl From<MoneyError> for ModelError {
    fn from(value: MoneyError) -> Self {
        Self::Money(value)
    }
}

impl From<TimeError> for ModelError {
    fn from(value: TimeError) -> Self {
        Self::Time(value)
    }
}
