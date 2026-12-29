//! Card commands (`docs/sheets/gemini.md` §3.2.3, §3.3): a card's statements, checking items
//! against one, moving an item to the next statement, paying a statement (which settles
//! everything on it at once), and installment purchases with their parcels.
//!
//! A statement belongs to the cycle it is paid in, one per card and cycle, chosen when it is
//! opened. A purchase belongs to the cycle it is recorded in and goes on the card's statement of
//! that cycle; moving it to another statement moves it to that statement's cycle. Parcel `k` of
//! an installment purchase is in the `k − 1`-th cycle after the first parcel's; every parcel
//! keeps the purchase date.

use oeconomicae_model::{
    AccountId, AccountKind, Entry, EntryId, Flow, InstallmentPlan, InstallmentPlanId, SectionId,
    Settlement, Statement, StatementId,
};
use oeconomicae_time::{CivilDate, Cycle};
use serde_json::{Map, Value, json};

use crate::commands::CommandSpec;
use crate::params;
use crate::record_cmds::{
    cycle_param, cycle_row, date, entry_open, find_entry, invalid, open_cycle, operating,
    write_entry,
};
use crate::{AfterWrite, EngineError, Session, Write};

pub fn specs() -> Vec<CommandSpec> {
    let spec = |id, label, params, run| CommandSpec {
        id,
        label,
        menu: &[],
        shortcut: None,
        params,
        enabled: operating,
        run,
    };
    vec![
        spec(
            "statement.create",
            "Abrir fatura",
            r#"{"card":uuid,"cycle":usize,"closing":date,"due":date}"#,
            create_statement,
        ),
        spec(
            "statement.pay",
            "Pagar fatura",
            r#"{"id":uuid,"date":date}"#,
            pay_statement,
        ),
        spec(
            "entry.check",
            "Conferir item da fatura",
            r#"{"id":uuid,"checked":bool}"#,
            check_entry,
        ),
        spec(
            "entry.moveToNextStatement",
            "Mover para a próxima fatura",
            r#"{"id":uuid}"#,
            move_to_next_statement,
        ),
        spec(
            "installment.add",
            "Nova compra parcelada",
            r#"{"section":uuid,"cycle":usize,"date":date,"description":string,"total":decimal,"count":u16}"#,
            add_installments,
        ),
    ]
}

/// The usual closing and due dates of `card`'s statement paid in `cycle`: the first day of the
/// cycle that falls on the card's due day (the month's last day when shorter), and the last
/// closing day before it. `None` when the cycle has no such day.
pub fn default_statement_dates(kind: AccountKind, cycle: Cycle) -> Option<(CivilDate, CivilDate)> {
    let AccountKind::Card {
        closing_day,
        due_day,
        ..
    } = kind
    else {
        return None;
    };
    // The day itself, or a month's last day when the month is shorter than the day.
    let falls_on = |date: CivilDate, day: u8| {
        date.day() == day
            || (date.day() < day && date.succ().is_ok_and(|next| next.month() != date.month()))
    };
    let mut due = None;
    let mut date = cycle.start();
    for _ in 0..=cycle.days() {
        if falls_on(date, due_day) {
            due = Some(date);
            break;
        }
        if date >= cycle.end() {
            break;
        }
        date = date.succ().ok()?;
    }
    let due = due?;
    let mut closing = due;
    for _ in 0..62 {
        closing = closing.pred().ok()?;
        if falls_on(closing, closing_day) {
            return Some((closing, due));
        }
    }
    None
}

/// The card a section moves, when the section is a card's.
fn card_of(session: &Session, section: SectionId) -> Option<AccountId> {
    let config = session.fiscal_year()?.config();
    let section = config.section(section)?;
    (section.settlement == Settlement::OnStatementPayment).then_some(section.means)
}

fn statements(session: &Session) -> Vec<Statement> {
    session
        .year_data()
        .map(|data| data.statements.clone())
        .unwrap_or_default()
}

/// The statement of `entry`'s card in its cycle, when `entry` is a card's and there is one.
fn statement_of(session: &Session, entry: &Entry) -> Option<Statement> {
    let card = card_of(session, entry.section)?;
    statements(session)
        .into_iter()
        .find(|s| s.card() == card && s.cycle() == entry.cycle)
}

/// Puts a card item on the card's statement of its cycle when that is open; otherwise (none
/// yet, or already paid) it waits for one.
pub(crate) fn attach_to_open_statement(session: &Session, entry: &mut Entry) {
    entry.statement = statement_of(session, entry)
        .filter(|s| s.paid().is_none())
        .map(|s| s.id());
}

/// Puts a card purchase on the card's statement of its cycle, when there is one; without it the
/// purchase waits for it (`statement.create` collects it). A paid statement takes nothing more.
pub(crate) fn attach_to_statement(session: &Session, entry: &mut Entry) -> Result<(), EngineError> {
    if card_of(session, entry.section).is_none() || entry.is_settled() {
        return Ok(());
    }
    entry.statement = None;
    let Some(own) = statement_of(session, entry) else {
        return Ok(());
    };
    if own.paid().is_some() {
        return Err(invalid(format!(
            "a fatura deste cartão no ciclo {} já foi paga; lance a compra em outro ciclo",
            entry.cycle.saturating_add(1)
        )));
    }
    entry.statement = Some(own.id());
    Ok(())
}

/// An unpaid card purchase, by id.
fn card_purchase(
    session: &Session,
    map: &Map<String, Value>,
) -> Result<(Entry, AccountId), EngineError> {
    let entry = find_entry(session, map)?;
    let card = card_of(session, entry.section)
        .ok_or_else(|| invalid("o item não é de uma seção de cartão"))?;
    if entry.is_settled() {
        return Err(invalid("a fatura deste item já foi paga"));
    }
    Ok((entry, card))
}

/// Opens a card's statement in cycle `cycle` and attaches the card's purchases of that cycle
/// that are not on a statement yet.
fn create_statement(session: &mut Session, params: &Value) -> Result<Value, EngineError> {
    let map = params::object(params, &["card", "cycle", "closing", "due"])?;
    let card = AccountId::new(params::uuid(map, "card")?);
    let is_card = session
        .fiscal_year()
        .and_then(|year| year.config().account(card))
        .is_some_and(|a| a.is_card());
    if !is_card {
        return Err(invalid("card: escolha um cartão"));
    }
    let (cycle, _) = cycle_param(session, map)?;
    let statement = Statement::new(
        StatementId::new(session.new_id()?),
        card,
        cycle,
        date(map, "closing")?,
        date(map, "due")?,
    )?;
    open_cycle(session, cycle)?;
    let taken = statements(session)
        .iter()
        .any(|s| s.card() == card && s.cycle() == cycle);
    if taken {
        return Err(invalid(format!(
            "este cartão já tem a fatura do ciclo {}",
            cycle.saturating_add(1)
        )));
    }
    let entries: Vec<Entry> = session
        .year_data()
        .map(|data| data.entries.clone())
        .unwrap_or_default();
    let mut collected = Vec::new();
    for entry in &entries {
        if card_of(session, entry.section) == Some(card)
            && entry.statement.is_none()
            && !entry.is_settled()
            && entry.cycle == cycle
        {
            collected.push(entry.id.to_string());
        }
    }
    let cycle_id = cycle_row(session, cycle)?;
    let (_, year_id) = session.row_writer()?;
    session.begin_write(
        Write::Rpc {
            function: "create_statement",
            args: json!({
                "p_id": statement.id().to_string(),
                "p_year": year_id.to_string(),
                "p_cycle": cycle_id.to_string(),
                "p_card": card.to_string(),
                "p_closing": statement.closing().to_string(),
                "p_due": statement.due().to_string(),
                "p_entries": collected,
            }),
        },
        AfterWrite::Year(year_id),
    )?;
    Ok(json!({"id": statement.id().to_string(), "collected": collected.len()}))
}

/// Pays a statement on `date`: everything on it settles at its (checked) planned amount and
/// counts in the paying checking account in the statement's cycle, in one transaction.
fn pay_statement(session: &mut Session, params: &Value) -> Result<Value, EngineError> {
    let map = params::object(params, &["id", "date"])?;
    let id = StatementId::new(params::uuid(map, "id")?);
    let statement = statements(session)
        .into_iter()
        .find(|s| s.id() == id)
        .ok_or_else(|| invalid("id: fatura inexistente"))?;
    if statement.paid().is_some() {
        return Err(invalid("esta fatura já foi paga"));
    }
    let paid_on = date(map, "date")?;
    open_cycle(session, statement.cycle())?;
    let (_, year_id) = session.row_writer()?;
    session.begin_write(
        Write::Rpc {
            function: "pay_statement",
            args: json!({"p_statement": id.to_string(), "p_date": paid_on.to_string()}),
        },
        AfterWrite::Year(year_id),
    )?;
    Ok(Value::Null)
}

/// Marks a purchase as checked (or not) against its statement.
fn check_entry(session: &mut Session, params: &Value) -> Result<Value, EngineError> {
    let map = params::object(params, &["id", "checked"])?;
    let (mut entry, _) = card_purchase(session, map)?;
    entry.checked = params::boolean(map, "checked")?;
    entry_open(session, &entry)?;
    write_entry(session, &entry, false)
}

/// Moves a purchase to the card's next unpaid statement (in a later cycle): its statement and
/// cycle change, its purchase date does not.
fn move_to_next_statement(session: &mut Session, params: &Value) -> Result<Value, EngineError> {
    let map = params::object(params, &["id"])?;
    let (mut entry, card) = card_purchase(session, map)?;
    entry_open(session, &entry)?;
    let next = statements(session)
        .into_iter()
        .filter(|s| s.card() == card && s.paid().is_none() && s.cycle() > entry.cycle)
        .min_by_key(|s| s.cycle())
        .ok_or_else(|| invalid("abra antes a fatura seguinte deste cartão"))?;
    entry.statement = Some(next.id());
    entry.cycle = next.cycle();
    let year = session.fiscal_year().ok_or(EngineError::NoFiscalYear)?;
    year.check_entry(&entry)?;
    entry_open(session, &entry)?;
    write_entry(session, &entry, false)
}

/// An installment purchase: the plan and its parcels (`1/n` carries the leftover centavos),
/// parcel 1 in cycle `cycle` and parcel `k` in the `k − 1`-th cycle after it, all dated on the
/// purchase and written in one transaction. The parcels after this year's last cycle are carried
/// into the next year when it starts.
fn add_installments(session: &mut Session, params: &Value) -> Result<Value, EngineError> {
    let map = params::object(
        params,
        &["section", "cycle", "date", "description", "total", "count"],
    )?;
    let section = SectionId::new(params::uuid(map, "section")?);
    if card_of(session, section).is_none() {
        return Err(invalid("compras parceladas são de seções de cartão"));
    }
    let (first, _) = cycle_param(session, map)?;
    open_cycle(session, first)?;
    let purchase = date(map, "date")?;
    let plan = InstallmentPlan::new(
        InstallmentPlanId::new(session.new_id()?),
        section,
        purchase,
        params::text(map, "description")?,
        params::money(map, "total")?,
        params::integer(map, "count")?,
    )?;
    let year = session
        .fiscal_year()
        .ok_or(EngineError::NoFiscalYear)?
        .clone();
    let cycles = year.calendar().cycles().len();
    let mut parcels = Vec::new();
    for (index, (installment, amount)) in plan.parcels()?.into_iter().enumerate() {
        let Some(cycle) = first.checked_add(index).filter(|cycle| *cycle < cycles) else {
            break;
        };
        let mut parcel = Entry::planned(
            EntryId::new(session.new_id()?),
            section,
            cycle,
            purchase,
            plan.description(),
            Flow::Out,
            amount,
        )?;
        parcel.installment = Some((plan.id(), installment));
        attach_to_statement(session, &mut parcel)?;
        year.check_entry(&parcel)?;
        parcels.push(parcel);
    }
    let (rows, year_id) = session.row_writer()?;
    let parcel_rows = parcels
        .iter()
        .map(|p| Ok(rows.entry(p, cycle_row(session, p.cycle)?)))
        .collect::<Result<Vec<Value>, EngineError>>()?;
    session.begin_write(
        Write::Rpc {
            function: "create_installment_plan",
            args: json!({
                "p_plan": rows.installment_plan(&plan),
                "p_parcels": parcel_rows,
            }),
        },
        AfterWrite::Year(year_id),
    )?;
    let carried = usize::from(plan.count()).saturating_sub(parcels.len());
    Ok(json!({
        "id": plan.id().to_string(),
        "parcels": parcels.len(),
        "carried": carried,
    }))
}
