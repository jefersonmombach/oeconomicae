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
mod in_use;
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
pub use in_use::InUse;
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
    /// A year reopens only until its last cycle ends.
    YearOver(CivilDate),
    /// A year closes only once every cycle is closed; this many are open.
    OpenCycles(usize),
    /// A reopened year keeps every cycle and its first day; new cycles go after the last.
    CyclesFrozen,
    /// A reopened year's records use this account: only its name may change.
    AccountInUse(AccountId),
    /// A reopened year's records use this section: only its name, order and display may change.
    SectionInUse(SectionId),
    /// A record names a cycle the year does not have (its index).
    UnknownCycle(usize),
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

/// The Portuguese for a term the model names in an error (`"section name"`, `"start the
/// year"`); the term itself if it has none.
fn pt(term: &str) -> &str {
    match term {
        "account name" => "o nome da conta",
        "adjustment reason" => "o motivo do ajuste",
        "budget" => "o orçamento",
        "entry description" => "a descrição do lançamento",
        "estimated amount" => "o valor estimado",
        "installment description" => "a descrição do parcelamento",
        "installment total" => "o total do parcelamento",
        "paid amount" => "o valor pago",
        "planned amount" => "o valor previsto",
        "section name" => "o nome da seção",
        "settled amount" => "o valor realizado",
        "template description" => "a descrição do lançamento recorrente",
        "transfer amount" => "o valor da transferência",
        "change the configuration" => "alterar a configuração",
        "change the cycles" => "alterar os ciclos",
        "close the year" => "encerrar o exercício",
        "record entries" => "lançar",
        "record transfers" => "transferir",
        "start the year" => "iniciar o exercício",
        "reopen the year" => "reabrir o exercício",
        "resume the year" => "retomar o exercício",
        other => other,
    }
}

fn state_pt(state: YearState) -> &'static str {
    match state {
        YearState::Configuring => "em configuração",
        YearState::Operating => "em operação",
        YearState::Reopened => "reaberto para ajustes",
        YearState::Closed => "encerrado",
    }
}

/// Messages in Portuguese, the app's language; ids are shown as they are (the engine replaces
/// them with names where it can).
impl fmt::Display for ModelError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Money(err) => write!(f, "{err}"),
            Self::Time(err) => write!(f, "{err}"),
            Self::Empty(what) => write!(f, "{} não pode ficar em branco", pt(what)),
            Self::Negative(what) => write!(f, "{} não pode ser negativo", pt(what)),
            Self::NotPositive(what) => write!(f, "{} precisa ser maior que zero", pt(what)),
            Self::DuplicateId(id) => write!(f, "identificador repetido: {id}"),
            Self::UnknownAccount(id) => write!(f, "a conta {id} não existe"),
            Self::UnknownSection(id) => write!(f, "a seção {id} não existe"),
            Self::NoCheckingAccount => write!(f, "falta uma conta corrente"),
            Self::NoSections => write!(f, "falta ao menos uma seção"),
            Self::InvalidCardDays {
                closing_day,
                due_day,
            } => write!(
                f,
                "os dias de fechamento ({closing_day}) e vencimento ({due_day}) do cartão vão de 1 a 31"
            ),
            Self::SettlementNeedsCard(id) => write!(
                f,
                "a seção {id} é efetivada no pagamento da fatura, então o meio precisa ser um cartão"
            ),
            Self::SettlementNeedsChecking(id) => write!(
                f,
                "a seção {id} usa um cartão, então é efetivada no pagamento da fatura"
            ),
            Self::InstallmentsNeedCard(id) => {
                write!(
                    f,
                    "a seção {id} só pode ter parcelamento se o meio for um cartão"
                )
            }
            Self::CardPaidFromNonChecking(id) => {
                write!(f, "o cartão {id} precisa ser pago por uma conta corrente")
            }
            Self::InstallmentsNotAllowed(id) => {
                write!(f, "a seção {id} não aceita compras parceladas")
            }
            Self::FlowNotAllowed(id) => {
                write!(f, "a seção {id} não aceita este tipo de movimento")
            }
            Self::StatementOnNonCardSection(id) => {
                write!(f, "a seção {id} não é de cartão e não tem faturas")
            }
            Self::WrongYearState { state, action } => write!(
                f,
                "não é possível {} com o exercício {}",
                pt(action),
                state_pt(*state)
            ),
            Self::YearsNotContiguous => write!(
                f,
                "o próximo exercício precisa começar no dia seguinte ao fim deste e ter um rótulo maior"
            ),
            Self::YearOver(end) => write!(
                f,
                "o exercício terminou em {}; só é possível reabri-lo até o fim do último ciclo",
                end.to_br_string()
            ),
            Self::OpenCycles(1) => write!(
                f,
                "o exercício ainda tem 1 ciclo aberto; feche-o antes de encerrar"
            ),
            Self::OpenCycles(open) => write!(
                f,
                "o exercício ainda tem {open} ciclos abertos; feche-os antes de encerrar"
            ),
            Self::CyclesFrozen => write!(
                f,
                "com o exercício reaberto, nenhum ciclo é removido e o primeiro começa no mesmo \
                 dia; ciclos novos vão depois do último"
            ),
            Self::AccountInUse(id) => write!(
                f,
                "a conta {id} já tem movimentos neste exercício: com ele reaberto, só o nome dela \
                 pode mudar, e o saldo inicial digitado enquanto o primeiro ciclo estiver aberto"
            ),
            Self::SectionInUse(id) => write!(
                f,
                "a seção {id} já tem lançamentos ou orçamentos neste exercício: com ele reaberto, \
                 só o nome, a ordem e a exibição dela podem mudar"
            ),
            Self::UnknownCycle(index) => {
                write!(
                    f,
                    "o ciclo {} não existe neste exercício",
                    index.saturating_add(1)
                )
            }
            Self::SameAccountTransfer(id) => {
                write!(
                    f,
                    "a transferência precisa de duas contas diferentes ({id})"
                )
            }
            Self::ZeroAdjustment => write!(f, "um ajuste não pode ser zero"),
            Self::InvalidInstallment { number, count } => {
                write!(f, "parcela inválida: {number}/{count}")
            }
            Self::InstallmentCount(count) => write!(
                f,
                "o número de parcelas ({count}) vai de 2 a {}",
                InstallmentPlan::MAX_COUNT
            ),
            Self::DueBeforeClosing { closing, due } => {
                write!(
                    f,
                    "o vencimento da fatura ({}) é antes do fechamento ({})",
                    due.to_br_string(),
                    closing.to_br_string()
                )
            }
            Self::AlreadySettled(id) => write!(f, "o lançamento {id} já foi efetivado"),
            Self::StatementAlreadyPaid(id) => write!(f, "a fatura {id} já foi paga"),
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
