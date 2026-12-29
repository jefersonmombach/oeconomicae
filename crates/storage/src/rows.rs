//! The fiscal-year tables and the model types they hold, both ways.
//!
//! Amounts travel as decimal text: reads cast `NUMERIC` columns to `text` in the select, writes
//! send strings, so no amount ever passes through floating point. Dates travel as `YYYY-MM-DD`.
//! Rows read are checked by the model's own constructors, so a row the model would refuse is an
//! error, not a value.

use std::collections::BTreeMap;

use serde::Deserialize;
use serde_json::{Map, Value, json};
use uuid::Uuid;

use oeconomicae_model::{
    AccountId, AccountKind, Adjustment, AdjustmentId, Budget, Configuration, CycleId, Direction,
    Entry, EntryId, FiscalYearBook, FiscalYearId, Flow, HouseholdId, Installment, InstallmentPlan,
    InstallmentPlanId, MoneyAccount, RecurringTemplate, Section, SectionDisplay, SectionId,
    Settlement, Statement, StatementId, TemplateId, Transfer, TransferId, YearState,
};
use oeconomicae_money::{CurrencyCode, Money};
use oeconomicae_time::{CivilDate, Cycle, FiscalYear, Timestamp};

use crate::StorageError;

/// The household's fiscal years with their cycles, newest first.
pub(crate) const YEAR_LIST_SELECT: &str = "id,household_id,label,state,cycles(start_date,end_date)";

/// One fiscal year with everything in it.
pub(crate) const YEAR_SELECT: &str = concat!(
    "id,household_id,label,state,copied_from,",
    "cycles(id,start_date,end_date,closed_at),",
    "money_accounts(id,name,kind,closing_day,due_day,paid_from_account_id,opening_balance::text,",
    "copied_from),",
    "sections(id,name,position,display,direction,means_account_id,settlement,budget::text,",
    "installments_allowed,copied_from),",
    "recurring_templates(id,section_id,description,flow,estimated::text),",
    "budgets(cycle_id,section_id,amount::text),",
    "statements(id,cycle_id,card_account_id,closing_date,due_date,paid_amount::text,paid_at),",
    "installment_plans(id,section_id,purchase_date,description,total::text,installment_count),",
    "entries(id,cycle_id,section_id,date,description,flow,planned::text,settled_amount::text,settled_at,",
    "statement_id,installment_plan_id,installment_number,installment_count,checked,",
    "created_by,created_at,updated_by,updated_at),",
    "transfers(id,cycle_id,date,from_account_id,to_account_id,amount::text),",
    "adjustments(id,cycle_id,account_id,date,amount::text,reason)",
);

/// The signed-in user's household, with its members and pending invitations.
pub(crate) const HOUSEHOLD_SELECT: &str = concat!(
    "id,name,household_members(user_id,role,email,created_at),",
    "household_invites(id,email,created_at)",
);

/// What a member may do in the household (`docs/gaps.md` G13).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MemberRole {
    /// Configures fiscal years, closes cycles and manages members.
    Owner,
    /// Does the day to day: entries, transfers, budgets, statements, installments.
    Member,
}

/// Someone in the household.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Member {
    /// The Auth user id.
    pub user_id: String,
    pub email: String,
    pub role: MemberRole,
}

/// An invitation the household sent and nobody accepted yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Invite {
    pub id: Uuid,
    pub email: String,
    pub created_at: Timestamp,
}

/// The signed-in user's household.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Household {
    pub id: HouseholdId,
    pub name: String,
    /// The owner first, then the members in the order they joined.
    pub members: Vec<Member>,
    pub invites: Vec<Invite>,
}

/// An invitation waiting for the signed-in user's verified e-mail.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingInvite {
    pub id: Uuid,
    pub household_name: String,
    /// The e-mail of who sent it, while they are still in that household.
    pub invited_by: Option<String>,
    pub created_at: Timestamp,
}

/// Who created an entry and who changed it last, as the database stamped them. A user id is
/// `None` when the row predates authorship or the account was deleted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntryAuthorship {
    pub created_by: Option<String>,
    pub created_at: Timestamp,
    pub updated_by: Option<String>,
    pub updated_at: Timestamp,
}

/// A fiscal year as listed: enough to choose which one to load.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct YearSummary {
    pub id: FiscalYearId,
    pub household: HouseholdId,
    pub label: i32,
    pub state: YearState,
    /// `None` while the year has no cycles yet.
    pub calendar: Option<FiscalYear>,
}

/// A fiscal year read from the database: the model's book and records, plus the row ids the
/// model does not hold.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadedYear {
    pub id: FiscalYearId,
    pub book: FiscalYearBook,
    /// The id of each cycle of `book.calendar()`, in the same order.
    pub cycle_ids: Vec<CycleId>,
    /// Whether each cycle is closed (and so locked), in the same order.
    pub closed_cycles: Vec<bool>,
    pub entries: Vec<Entry>,
    pub transfers: Vec<Transfer>,
    pub adjustments: Vec<Adjustment>,
    pub budgets: Vec<Budget>,
    pub statements: Vec<Statement>,
    pub installment_plans: Vec<InstallmentPlan>,
    /// The year this one was copied from, if any.
    pub copied_from: Option<FiscalYearId>,
    /// For each money account copied from the previous year, the account it was copied from.
    pub account_origins: BTreeMap<AccountId, AccountId>,
    /// For each section copied from the previous year, the section it was copied from.
    pub section_origins: BTreeMap<SectionId, SectionId>,
    /// Who created and last changed each entry.
    pub authorship: BTreeMap<EntryId, EntryAuthorship>,
}

// ---- reading ----------------------------------------------------------------------------------

#[derive(Deserialize)]
struct YearHeaderRow {
    id: String,
    household_id: String,
    label: i32,
    state: String,
    cycles: Vec<CycleRow>,
}

#[derive(Deserialize)]
struct YearRow {
    id: String,
    household_id: String,
    label: i32,
    state: String,
    #[serde(default)]
    copied_from: Option<String>,
    cycles: Vec<CycleRow>,
    money_accounts: Vec<AccountRow>,
    sections: Vec<SectionRow>,
    recurring_templates: Vec<TemplateRow>,
    budgets: Vec<BudgetRow>,
    statements: Vec<StatementRow>,
    installment_plans: Vec<PlanRow>,
    entries: Vec<EntryRow>,
    transfers: Vec<TransferRow>,
    adjustments: Vec<AdjustmentRow>,
}

#[derive(Deserialize)]
struct CycleRow {
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    closed_at: Option<String>,
    start_date: String,
    end_date: String,
}

#[derive(Deserialize)]
struct AccountRow {
    id: String,
    name: String,
    kind: String,
    closing_day: Option<i16>,
    due_day: Option<i16>,
    paid_from_account_id: Option<String>,
    opening_balance: String,
    #[serde(default)]
    copied_from: Option<String>,
}

#[derive(Deserialize)]
struct SectionRow {
    id: String,
    name: String,
    position: i16,
    display: String,
    direction: String,
    means_account_id: String,
    settlement: String,
    budget: Option<String>,
    installments_allowed: bool,
    #[serde(default)]
    copied_from: Option<String>,
}

#[derive(Deserialize)]
struct TemplateRow {
    id: String,
    section_id: String,
    description: String,
    flow: String,
    estimated: String,
}

#[derive(Deserialize)]
struct BudgetRow {
    cycle_id: String,
    section_id: String,
    amount: String,
}

#[derive(Deserialize)]
struct StatementRow {
    id: String,
    cycle_id: String,
    card_account_id: String,
    closing_date: String,
    due_date: String,
    paid_amount: Option<String>,
    paid_at: Option<String>,
}

#[derive(Deserialize)]
struct PlanRow {
    id: String,
    section_id: String,
    purchase_date: String,
    description: String,
    total: String,
    installment_count: i16,
}

#[derive(Deserialize)]
struct EntryRow {
    id: String,
    cycle_id: String,
    section_id: String,
    date: String,
    description: String,
    flow: String,
    planned: String,
    settled_amount: Option<String>,
    settled_at: Option<String>,
    statement_id: Option<String>,
    installment_plan_id: Option<String>,
    installment_number: Option<i16>,
    installment_count: Option<i16>,
    #[serde(default)]
    checked: bool,
    #[serde(default)]
    created_by: Option<String>,
    #[serde(default)]
    created_at: Option<String>,
    #[serde(default)]
    updated_by: Option<String>,
    #[serde(default)]
    updated_at: Option<String>,
}

#[derive(Deserialize)]
struct TransferRow {
    id: String,
    cycle_id: String,
    date: String,
    from_account_id: String,
    to_account_id: String,
    amount: String,
}

#[derive(Deserialize)]
struct AdjustmentRow {
    id: String,
    cycle_id: String,
    account_id: String,
    date: String,
    amount: String,
    reason: String,
}

fn bad(what: &str, detail: impl std::fmt::Display) -> StorageError {
    StorageError::InvalidResponse(format!("{what}: {detail}"))
}

fn uuid(text: &str) -> Result<Uuid, StorageError> {
    Uuid::parse_str(text).map_err(|err| bad("id inválido", err))
}

fn date(text: &str) -> Result<CivilDate, StorageError> {
    CivilDate::parse_iso(text).map_err(|err| bad("data inválida", err))
}

fn money(text: &str) -> Result<Money, StorageError> {
    Money::from_decimal_str(text, CurrencyCode::BRL).map_err(|err| bad("valor inválido", err))
}

fn small<T: TryFrom<i16>>(value: i16, what: &str) -> Result<T, StorageError> {
    T::try_from(value).map_err(|_| bad(what, value))
}

fn flow(text: &str) -> Result<Flow, StorageError> {
    match text {
        "in" => Ok(Flow::In),
        "out" => Ok(Flow::Out),
        other => Err(bad("fluxo desconhecido", other)),
    }
}

fn state(text: &str) -> Result<YearState, StorageError> {
    match text {
        "configuring" => Ok(YearState::Configuring),
        "operating" => Ok(YearState::Operating),
        "reopened" => Ok(YearState::Reopened),
        "closed" => Ok(YearState::Closed),
        other => Err(bad("estado de exercício desconhecido", other)),
    }
}

fn model<T>(result: Result<T, oeconomicae_model::ModelError>) -> Result<T, StorageError> {
    result.map_err(|err| bad("registro recusado pelo modelo", err))
}

/// A year's cycles in date order, and each cycle's row id when the select asked for it.
/// (`id`, closed) of each cycle, in date order.
type CyclesRead = (FiscalYear, Vec<(Option<String>, bool)>);

/// Cycles in date order with their ids; `None` when there are none yet.
fn calendar(label: i32, rows: &[CycleRow]) -> Result<Option<CyclesRead>, StorageError> {
    if rows.is_empty() {
        return Ok(None);
    }
    let mut cycles = rows
        .iter()
        .map(|row| {
            let cycle = Cycle::new(date(&row.start_date)?, date(&row.end_date)?)
                .map_err(|err| bad("ciclo inválido", err))?;
            Ok((cycle, (row.id.clone(), row.closed_at.is_some())))
        })
        .collect::<Result<Vec<_>, StorageError>>()?;
    cycles.sort_by_key(|(cycle, _)| cycle.start());
    let (cycles, ids): (Vec<_>, Vec<_>) = cycles.into_iter().unzip();
    let year = FiscalYear::new(label, cycles).map_err(|err| bad("ciclos inválidos", err))?;
    Ok(Some((year, ids)))
}

#[derive(Deserialize)]
struct HouseholdRow {
    id: String,
    name: String,
    household_members: Vec<MemberRow>,
    household_invites: Vec<InviteRow>,
}

#[derive(Deserialize)]
struct MemberRow {
    user_id: String,
    role: String,
    email: Option<String>,
    created_at: String,
}

#[derive(Deserialize)]
struct InviteRow {
    id: String,
    email: String,
    created_at: String,
}

#[derive(Deserialize)]
struct PendingInviteRow {
    id: String,
    household_name: String,
    invited_by: Option<String>,
    created_at: String,
}

fn timestamp(text: &str) -> Result<Timestamp, StorageError> {
    Timestamp::parse_rfc3339(text).map_err(|err| bad("data e hora inválidas", err))
}

/// Reads the response of a household listing.
pub(crate) fn decode_households(value: Value) -> Result<Vec<Household>, StorageError> {
    let rows: Vec<HouseholdRow> =
        serde_json::from_value(value).map_err(|err| bad("lista de famílias", err))?;
    rows.into_iter()
        .map(|row| {
            let mut members = row
                .household_members
                .into_iter()
                .map(|m| {
                    let role = match m.role.as_str() {
                        "owner" => MemberRole::Owner,
                        "member" => MemberRole::Member,
                        other => return Err(bad("papel desconhecido", other)),
                    };
                    let joined = timestamp(&m.created_at)?;
                    let member = Member {
                        user_id: m.user_id,
                        email: m.email.unwrap_or_default(),
                        role,
                    };
                    Ok((member.role != MemberRole::Owner, joined, member))
                })
                .collect::<Result<Vec<_>, StorageError>>()?;
            members.sort_by_key(|(not_owner, joined, _)| (*not_owner, *joined));
            let mut invites = row
                .household_invites
                .into_iter()
                .map(|i| {
                    Ok(Invite {
                        id: uuid(&i.id)?,
                        email: i.email,
                        created_at: timestamp(&i.created_at)?,
                    })
                })
                .collect::<Result<Vec<_>, StorageError>>()?;
            invites.sort_by_key(|i| i.created_at);
            Ok(Household {
                id: HouseholdId::new(uuid(&row.id)?),
                name: row.name,
                members: members.into_iter().map(|(_, _, m)| m).collect(),
                invites,
            })
        })
        .collect()
}

/// Reads the response of `my_invites`.
pub(crate) fn decode_pending_invites(value: Value) -> Result<Vec<PendingInvite>, StorageError> {
    let rows: Vec<PendingInviteRow> =
        serde_json::from_value(value).map_err(|err| bad("convites", err))?;
    rows.into_iter()
        .map(|row| {
            Ok(PendingInvite {
                id: uuid(&row.id)?,
                household_name: row.household_name,
                invited_by: row.invited_by,
                created_at: timestamp(&row.created_at)?,
            })
        })
        .collect()
}

/// Reads the response of a fiscal-year listing.
pub(crate) fn decode_year_list(value: Value) -> Result<Vec<YearSummary>, StorageError> {
    let rows: Vec<YearHeaderRow> =
        serde_json::from_value(value).map_err(|err| bad("lista de exercícios", err))?;
    rows.into_iter()
        .map(|row| {
            Ok(YearSummary {
                id: FiscalYearId::new(uuid(&row.id)?),
                household: HouseholdId::new(uuid(&row.household_id)?),
                label: row.label,
                state: state(&row.state)?,
                calendar: calendar(row.label, &row.cycles)?.map(|(year, _)| year),
            })
        })
        .collect()
}

/// Reads the response of a one-year load (an array of exactly one year).
pub(crate) fn decode_year(value: Value) -> Result<LoadedYear, StorageError> {
    let mut rows: Vec<YearRow> =
        serde_json::from_value(value).map_err(|err| bad("exercício", err))?;
    if rows.len() != 1 {
        return Err(bad("exercício", "não encontrado"));
    }
    let row = rows.remove(0);
    let label = row.label;
    let (fiscal_year, cycle_ids) = calendar(label, &row.cycles)?
        .ok_or_else(|| bad("exercício", format!("{label} ainda não tem ciclos")))?;
    let closed_cycles: Vec<bool> = cycle_ids.iter().map(|(_, closed)| *closed).collect();
    let cycle_ids = cycle_ids
        .iter()
        .map(|(id, _)| {
            let id = id.as_deref().ok_or_else(|| bad("ciclo", "sem id"))?;
            Ok(CycleId::new(uuid(id)?))
        })
        .collect::<Result<Vec<_>, StorageError>>()?;
    let starts: Vec<(CycleId, CivilDate)> = cycle_ids
        .iter()
        .copied()
        .zip(fiscal_year.cycles().iter().map(|cycle| cycle.start()))
        .collect();
    let cycle_start = |id: &str| -> Result<CivilDate, StorageError> {
        let id = CycleId::new(uuid(id)?);
        starts
            .iter()
            .find(|(cycle_id, _)| *cycle_id == id)
            .map(|(_, start)| *start)
            .ok_or_else(|| bad("orçamento", "ciclo desconhecido"))
    };
    // The index in the year's cycles of the cycle a record belongs to.
    let ids = cycle_ids.clone();
    let cycles = Cycles(&ids);

    let config = Configuration {
        currency: CurrencyCode::BRL,
        accounts: sorted(
            row.money_accounts
                .iter()
                .map(account)
                .collect::<Result<_, _>>()?,
            |a: &MoneyAccount| (a.name.clone(), a.id),
        ),
        sections: sorted(
            row.sections.iter().map(section).collect::<Result<_, _>>()?,
            |s: &Section| (s.order, s.id),
        ),
        templates: sorted(
            row.recurring_templates
                .iter()
                .map(template)
                .collect::<Result<_, _>>()?,
            |t: &RecurringTemplate| (t.description.clone(), t.id),
        ),
    };
    let household = HouseholdId::new(uuid(&row.household_id)?);
    let book = match state(&row.state)? {
        YearState::Configuring => FiscalYearBook::configuring(household, fiscal_year, config),
        // Being adjusted: its configuration is checked when it resumes.
        YearState::Reopened => FiscalYearBook::reopened(household, fiscal_year, config),
        YearState::Operating => {
            let mut book = FiscalYearBook::configuring(household, fiscal_year, config);
            model(book.start())?;
            book
        }
        YearState::Closed => {
            let mut book = FiscalYearBook::configuring(household, fiscal_year, config);
            model(book.start())?;
            // `close_fiscal_year` closed it, so none of its cycles was open.
            model(book.close(0))?;
            book
        }
    };

    let budgets = row
        .budgets
        .iter()
        .map(|b| {
            model(Budget::new(
                SectionId::new(uuid(&b.section_id)?),
                cycle_start(&b.cycle_id)?,
                money(&b.amount)?,
            ))
        })
        .collect::<Result<_, _>>()?;
    let account_origins = origins(&row.money_accounts, |a| (&a.id, &a.copied_from))?
        .into_iter()
        .map(|(id, from)| (AccountId::new(id), AccountId::new(from)))
        .collect();
    let authorship = row
        .entries
        .iter()
        .filter_map(|e| authorship(e).transpose())
        .collect::<Result<_, _>>()?;
    let section_origins = origins(&row.sections, |s| (&s.id, &s.copied_from))?
        .into_iter()
        .map(|(id, from)| (SectionId::new(id), SectionId::new(from)))
        .collect();
    Ok(LoadedYear {
        id: FiscalYearId::new(uuid(&row.id)?),
        copied_from: row
            .copied_from
            .as_deref()
            .map(uuid)
            .transpose()?
            .map(FiscalYearId::new),
        account_origins,
        section_origins,
        authorship,
        book,
        cycle_ids,
        closed_cycles,
        entries: sorted(
            row.entries
                .iter()
                .map(|e| entry(e, &cycles))
                .collect::<Result<_, _>>()?,
            |e: &Entry| (e.cycle, e.date, e.id),
        ),
        transfers: sorted(
            row.transfers
                .iter()
                .map(|t| transfer(t, &cycles))
                .collect::<Result<_, _>>()?,
            |t: &Transfer| (t.cycle(), t.date(), t.id()),
        ),
        adjustments: sorted(
            row.adjustments
                .iter()
                .map(|a| adjustment(a, &cycles))
                .collect::<Result<_, _>>()?,
            |a: &Adjustment| (a.cycle(), a.date(), a.id()),
        ),
        budgets: sorted(budgets, |b: &Budget| (b.cycle_start(), b.section())),
        statements: sorted(
            row.statements
                .iter()
                .map(|s| statement(s, &cycles))
                .collect::<Result<_, _>>()?,
            |s: &Statement| (s.cycle(), s.closing(), s.id()),
        ),
        installment_plans: sorted(
            row.installment_plans
                .iter()
                .map(plan)
                .collect::<Result<_, _>>()?,
            |p: &InstallmentPlan| (p.purchase_date(), p.id()),
        ),
    })
}

/// The `(id, copied_from)` pairs of the rows that were copied from the previous year.
fn origins<R>(
    rows: &[R],
    pair: impl Fn(&R) -> (&String, &Option<String>),
) -> Result<Vec<(Uuid, Uuid)>, StorageError> {
    rows.iter()
        .filter_map(|row| {
            let (id, from) = pair(row);
            from.as_deref().map(|from| Ok((uuid(id)?, uuid(from)?)))
        })
        .collect()
}

/// `items` in a stable order, so a year reads back the same however the server lists it.
fn sorted<T, K: Ord>(mut items: Vec<T>, key: impl FnMut(&T) -> K) -> Vec<T> {
    items.sort_by_key(key);
    items
}

fn account(row: &AccountRow) -> Result<MoneyAccount, StorageError> {
    let kind = match row.kind.as_str() {
        "checking" => AccountKind::Checking,
        "card" => {
            let (Some(closing), Some(due), Some(paid_from)) = (
                row.closing_day,
                row.due_day,
                row.paid_from_account_id.as_deref(),
            ) else {
                return Err(bad("cartão", "sem dia de fechamento, vencimento ou conta"));
            };
            AccountKind::Card {
                closing_day: small(closing, "dia de fechamento")?,
                due_day: small(due, "dia de vencimento")?,
                paid_from: AccountId::new(uuid(paid_from)?),
            }
        }
        other => return Err(bad("tipo de conta desconhecido", other)),
    };
    Ok(MoneyAccount {
        id: AccountId::new(uuid(&row.id)?),
        name: row.name.clone(),
        kind,
        opening_balance: money(&row.opening_balance)?,
    })
}

fn section(row: &SectionRow) -> Result<Section, StorageError> {
    Ok(Section {
        id: SectionId::new(uuid(&row.id)?),
        name: row.name.clone(),
        order: small(row.position, "posição")?,
        display: match row.display.as_str() {
            "principal_rows" => SectionDisplay::PrincipalRows,
            "subsheet" => SectionDisplay::Subsheet,
            other => return Err(bad("exibição desconhecida", other)),
        },
        direction: match row.direction.as_str() {
            "in" => Direction::In,
            "out" => Direction::Out,
            "both" => Direction::Both,
            other => return Err(bad("direção desconhecida", other)),
        },
        means: AccountId::new(uuid(&row.means_account_id)?),
        settlement: match row.settlement.as_str() {
            "on_execute" => Settlement::OnExecute,
            "immediate" => Settlement::Immediate,
            "on_statement_payment" => Settlement::OnStatementPayment,
            other => return Err(bad("liquidação desconhecida", other)),
        },
        budget: row.budget.as_deref().map(money).transpose()?,
        installments_allowed: row.installments_allowed,
    })
}

fn template(row: &TemplateRow) -> Result<RecurringTemplate, StorageError> {
    Ok(RecurringTemplate {
        id: TemplateId::new(uuid(&row.id)?),
        section: SectionId::new(uuid(&row.section_id)?),
        description: row.description.clone(),
        flow: flow(&row.flow)?,
        estimated: money(&row.estimated)?,
    })
}

/// A year's cycle ids, in cycle order.
struct Cycles<'a>(&'a [CycleId]);

impl Cycles<'_> {
    /// The index of the cycle with row id `id`.
    fn index(&self, id: &str) -> Result<usize, StorageError> {
        let id = CycleId::new(uuid(id)?);
        self.0
            .iter()
            .position(|cycle| *cycle == id)
            .ok_or_else(|| bad("registro", "ciclo desconhecido"))
    }
}

fn statement(row: &StatementRow, cycles: &Cycles<'_>) -> Result<Statement, StorageError> {
    let mut statement = model(Statement::new(
        StatementId::new(uuid(&row.id)?),
        AccountId::new(uuid(&row.card_account_id)?),
        cycles.index(&row.cycle_id)?,
        date(&row.closing_date)?,
        date(&row.due_date)?,
    ))?;
    match (row.paid_amount.as_deref(), row.paid_at.as_deref()) {
        (Some(amount), Some(at)) => model(statement.pay(date(at)?, money(amount)?))?,
        (None, None) => {}
        _ => return Err(bad("fatura", "pagamento incompleto")),
    }
    Ok(statement)
}

fn plan(row: &PlanRow) -> Result<InstallmentPlan, StorageError> {
    model(InstallmentPlan::new(
        InstallmentPlanId::new(uuid(&row.id)?),
        SectionId::new(uuid(&row.section_id)?),
        date(&row.purchase_date)?,
        row.description.clone(),
        money(&row.total)?,
        small(row.installment_count, "número de parcelas")?,
    ))
}

/// Who created and changed `row`, when the row says when (rows read without these columns do
/// not).
fn authorship(row: &EntryRow) -> Result<Option<(EntryId, EntryAuthorship)>, StorageError> {
    let (Some(created_at), Some(updated_at)) = (&row.created_at, &row.updated_at) else {
        return Ok(None);
    };
    Ok(Some((
        EntryId::new(uuid(&row.id)?),
        EntryAuthorship {
            created_by: row.created_by.clone(),
            created_at: timestamp(created_at)?,
            updated_by: row.updated_by.clone(),
            updated_at: timestamp(updated_at)?,
        },
    )))
}

fn entry(row: &EntryRow, cycles: &Cycles<'_>) -> Result<Entry, StorageError> {
    let mut entry = model(Entry::planned(
        EntryId::new(uuid(&row.id)?),
        SectionId::new(uuid(&row.section_id)?),
        cycles.index(&row.cycle_id)?,
        date(&row.date)?,
        row.description.clone(),
        flow(&row.flow)?,
        money(&row.planned)?,
    ))?;
    match (row.settled_amount.as_deref(), row.settled_at.as_deref()) {
        (Some(amount), Some(at)) => model(entry.settle(date(at)?, money(amount)?))?,
        (None, None) => {}
        _ => return Err(bad("lançamento", "execução incompleta")),
    }
    entry.statement = row
        .statement_id
        .as_deref()
        .map(|id| uuid(id).map(StatementId::new))
        .transpose()?;
    entry.installment = match (
        row.installment_plan_id.as_deref(),
        row.installment_number,
        row.installment_count,
    ) {
        (Some(plan), Some(number), Some(count)) => Some((
            InstallmentPlanId::new(uuid(plan)?),
            model(Installment::new(
                small(number, "parcela")?,
                small(count, "número de parcelas")?,
            ))?,
        )),
        (None, None, None) => None,
        _ => return Err(bad("lançamento", "parcela incompleta")),
    };
    entry.checked = row.checked;
    Ok(entry)
}

fn transfer(row: &TransferRow, cycles: &Cycles<'_>) -> Result<Transfer, StorageError> {
    model(Transfer::new(
        TransferId::new(uuid(&row.id)?),
        cycles.index(&row.cycle_id)?,
        date(&row.date)?,
        AccountId::new(uuid(&row.from_account_id)?),
        AccountId::new(uuid(&row.to_account_id)?),
        money(&row.amount)?,
    ))
}

fn adjustment(row: &AdjustmentRow, cycles: &Cycles<'_>) -> Result<Adjustment, StorageError> {
    model(Adjustment::new(
        AdjustmentId::new(uuid(&row.id)?),
        cycles.index(&row.cycle_id)?,
        date(&row.date)?,
        AccountId::new(uuid(&row.account_id)?),
        money(&row.amount)?,
        row.reason.clone(),
    ))
}

// ---- writing ----------------------------------------------------------------------------------

/// The `fiscal_years` row of a new year.
pub fn year_row(id: FiscalYearId, household: HouseholdId, label: i32) -> Value {
    json!({"id": id.to_string(), "household_id": household.to_string(), "label": label})
}

/// Builds the rows of one fiscal year's tables. Every row carries the year and its household.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RowWriter {
    pub year: FiscalYearId,
    pub household: HouseholdId,
}

fn text<T: std::fmt::Display>(value: Option<T>) -> Value {
    value.map_or(Value::Null, |v| Value::String(v.to_string()))
}

fn amount(money: Money) -> Value {
    Value::String(money.to_decimal_string())
}

fn flow_text(flow: Flow) -> &'static str {
    match flow {
        Flow::In => "in",
        Flow::Out => "out",
    }
}

impl RowWriter {
    fn row(&self, id: impl std::fmt::Display, fields: Value) -> Value {
        let mut row = Map::new();
        row.insert("id".to_string(), Value::String(id.to_string()));
        row.insert(
            "household_id".to_string(),
            Value::String(self.household.to_string()),
        );
        row.insert(
            "fiscal_year_id".to_string(),
            Value::String(self.year.to_string()),
        );
        if let Value::Object(fields) = fields {
            row.extend(fields);
        }
        Value::Object(row)
    }

    pub fn cycle(&self, id: CycleId, cycle: Cycle) -> Value {
        self.row(
            id,
            json!({"start_date": cycle.start().to_string(), "end_date": cycle.end().to_string()}),
        )
    }

    pub fn account(&self, account: &MoneyAccount) -> Value {
        let (kind, closing, due, paid_from) = match account.kind {
            AccountKind::Checking => ("checking", None, None, None),
            AccountKind::Card {
                closing_day,
                due_day,
                paid_from,
            } => ("card", Some(closing_day), Some(due_day), Some(paid_from)),
        };
        self.row(
            account.id,
            json!({
                "name": account.name,
                "kind": kind,
                "closing_day": closing,
                "due_day": due,
                "paid_from_account_id": text(paid_from),
                "opening_balance": amount(account.opening_balance),
            }),
        )
    }

    pub fn section(&self, section: &Section) -> Value {
        self.row(
            section.id,
            json!({
                "name": section.name,
                "position": section.order,
                "display": match section.display {
                    SectionDisplay::PrincipalRows => "principal_rows",
                    SectionDisplay::Subsheet => "subsheet",
                },
                "direction": match section.direction {
                    Direction::In => "in",
                    Direction::Out => "out",
                    Direction::Both => "both",
                },
                "means_account_id": section.means.to_string(),
                "settlement": match section.settlement {
                    Settlement::OnExecute => "on_execute",
                    Settlement::Immediate => "immediate",
                    Settlement::OnStatementPayment => "on_statement_payment",
                },
                "budget": section.budget.map_or(Value::Null, amount),
                "installments_allowed": section.installments_allowed,
            }),
        )
    }

    pub fn template(&self, template: &RecurringTemplate) -> Value {
        self.row(
            template.id,
            json!({
                "section_id": template.section.to_string(),
                "description": template.description,
                "flow": flow_text(template.flow),
                "estimated": amount(template.estimated),
            }),
        )
    }

    /// A budget row; the database identifies the cycle by id, the model by its start date.
    pub fn budget(&self, id: Uuid, budget: &Budget, cycle: CycleId) -> Value {
        self.row(
            id,
            json!({
                "cycle_id": cycle.to_string(),
                "section_id": budget.section().to_string(),
                "amount": amount(budget.amount()),
            }),
        )
    }

    /// The rows of records: `cycle` is the row id of the record's cycle (the model keeps its
    /// index).
    pub fn statement(&self, statement: &Statement, cycle: CycleId) -> Value {
        let paid = statement.paid();
        self.row(
            statement.id(),
            json!({
                "cycle_id": cycle.to_string(),
                "card_account_id": statement.card().to_string(),
                "closing_date": statement.closing().to_string(),
                "due_date": statement.due().to_string(),
                "paid_amount": paid.map_or(Value::Null, |p| amount(p.amount)),
                "paid_at": text(paid.map(|p| p.date)),
            }),
        )
    }

    pub fn installment_plan(&self, plan: &InstallmentPlan) -> Value {
        self.row(
            plan.id(),
            json!({
                "section_id": plan.section().to_string(),
                "purchase_date": plan.purchase_date().to_string(),
                "description": plan.description(),
                "total": amount(plan.total()),
                "installment_count": plan.count(),
            }),
        )
    }

    /// The rest of an installment purchase from the previous year, carried into this one: the
    /// same purchase, continuing plan `continues`.
    pub fn continued_installment_plan(
        &self,
        plan: &InstallmentPlan,
        continues: InstallmentPlanId,
    ) -> Value {
        let mut row = self.installment_plan(plan);
        if let Value::Object(fields) = &mut row {
            fields.insert(
                "continues".to_string(),
                Value::String(continues.to_string()),
            );
        }
        row
    }

    pub fn entry(&self, entry: &Entry, cycle: CycleId) -> Value {
        let settled = entry.settled();
        let installment = entry.installment;
        self.row(
            entry.id,
            json!({
                "cycle_id": cycle.to_string(),
                "section_id": entry.section.to_string(),
                "date": entry.date.to_string(),
                "description": entry.description,
                "flow": flow_text(entry.flow),
                "planned": amount(entry.planned),
                "settled_amount": settled.map_or(Value::Null, |s| amount(s.amount)),
                "settled_at": text(settled.map(|s| s.date)),
                "statement_id": text(entry.statement),
                "installment_plan_id": text(installment.map(|(plan, _)| plan)),
                "installment_number": installment.map(|(_, i)| i.number()),
                "installment_count": installment.map(|(_, i)| i.count()),
                "checked": entry.checked,
            }),
        )
    }

    pub fn transfer(&self, transfer: &Transfer, cycle: CycleId) -> Value {
        self.row(
            transfer.id(),
            json!({
                "cycle_id": cycle.to_string(),
                "date": transfer.date().to_string(),
                "from_account_id": transfer.from().to_string(),
                "to_account_id": transfer.to().to_string(),
                "amount": amount(transfer.amount()),
            }),
        )
    }

    pub fn adjustment(&self, adjustment: &Adjustment, cycle: CycleId) -> Value {
        self.row(
            adjustment.id(),
            json!({
                "cycle_id": cycle.to_string(),
                "account_id": adjustment.account().to_string(),
                "date": adjustment.date().to_string(),
                "amount": amount(adjustment.amount()),
                "reason": adjustment.reason(),
            }),
        )
    }
}
