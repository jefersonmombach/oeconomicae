//! Card commands (`docs/sheets/gemini.md` §3.2.3, §3.3): a card's statements, checking items
//! against one, moving an item to the next statement, paying a statement (which settles
//! everything on it at once), and installment purchases with their parcels.
//!
//! A purchase belongs to the statement it is attached to; until then it counts in the cycle
//! after its date (the open statement). A statement counts in the cycle of its due date, one per
//! card and cycle. Parcel 1 is dated on the purchase and parcel `k` on the first day of the
//! `k − 1`-th cycle after the purchase's, so each lands in its own statement whatever the
//! cycles' lengths.

use oeconomicae_model::{
    AccountId, AccountKind, Entry, EntryId, Flow, InstallmentPlan, InstallmentPlanId, SectionId,
    Settlement, Statement, StatementId,
};
use oeconomicae_time::{CivilDate, Cycle};
use serde_json::{Map, Value, json};

use crate::commands::CommandSpec;
use crate::params;
use crate::record_cmds::{
    cycle_of, date, entry_open, find_entry, invalid, open_on, operating, paid_next_year,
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
            r#"{"card":uuid,"closing":date,"due":date}"#,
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
            r#"{"section":uuid,"date":date,"description":string,"total":decimal,"count":u16}"#,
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

/// The cycle a purchase counts in now (its statement's, or the one after its date).
fn counted_cycle(session: &Session, entry: &Entry) -> Result<usize, EngineError> {
    let (Some(year), Some(data)) = (session.fiscal_year(), session.year_data()) else {
        return Err(EngineError::NoFiscalYear);
    };
    oeconomicae_analytics::entry_cycle(year, &data.records(), entry)?
        .ok_or_else(|| invalid("o item cai fora do exercício"))
}

/// Puts a new card purchase on the statement it is paid by: the card's statement due in the
/// cycle the purchase counts in, or, when that one is already paid, the card's next unpaid one.
/// Without a statement for that cycle yet, the purchase waits for it (`statement.create`
/// collects it).
pub(crate) fn attach_to_statement(session: &Session, entry: &mut Entry) -> Result<(), EngineError> {
    let Some(card) = card_of(session, entry.section) else {
        return Ok(());
    };
    if entry.statement.is_some() || entry.is_settled() {
        return Ok(());
    }
    let year = session.fiscal_year().ok_or(EngineError::NoFiscalYear)?;
    let Some(target) = oeconomicae_analytics::budget_cycle_for(year, entry.section, entry.date)?
    else {
        return Ok(());
    };
    let due_cycle = |s: &Statement| year.calendar().cycle_index_of(s.due());
    let card_statements: Vec<Statement> = statements(session)
        .into_iter()
        .filter(|s| s.card() == card)
        .collect();
    let Some(own) = card_statements
        .iter()
        .find(|s| due_cycle(s) == Some(target))
    else {
        return Ok(());
    };
    if own.paid().is_none() {
        entry.statement = Some(own.id());
        return Ok(());
    }
    let next = card_statements
        .iter()
        .filter(|s| s.paid().is_none() && due_cycle(s).is_some_and(|c| c > target))
        .min_by_key(|s| s.due())
        .ok_or_else(|| {
            invalid(format!(
                "a fatura do ciclo {} já foi paga; abra a fatura seguinte deste cartão para \
                 lançar esta compra",
                target.saturating_add(1)
            ))
        })?;
    entry.statement = Some(next.id());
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

/// Opens a card's statement for the cycle of its due date and attaches the card's purchases
/// counting in that cycle that are not on a statement yet.
fn create_statement(session: &mut Session, params: &Value) -> Result<Value, EngineError> {
    let map = params::object(params, &["card", "closing", "due"])?;
    let card = AccountId::new(params::uuid(map, "card")?);
    let is_card = session
        .fiscal_year()
        .and_then(|year| year.config().account(card))
        .is_some_and(|a| a.is_card());
    if !is_card {
        return Err(invalid("card: escolha um cartão"));
    }
    let statement = Statement::new(
        StatementId::new(session.new_id()?),
        card,
        date(map, "closing")?,
        date(map, "due")?,
    )?;
    let cycle = cycle_of(session, statement.due())?;
    open_on(session, statement.due())?;
    let year = session.fiscal_year().ok_or(EngineError::NoFiscalYear)?;
    let taken = statements(session)
        .iter()
        .any(|s| s.card() == card && year.calendar().cycle_index_of(s.due()) == Some(cycle));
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
            && counted_cycle(session, entry).ok() == Some(cycle)
        {
            collected.push(entry.id.to_string());
        }
    }
    let (_, year_id) = session.row_writer()?;
    session.begin_write(
        Write::Rpc {
            function: "create_statement",
            args: json!({
                "p_id": statement.id().to_string(),
                "p_year": year_id.to_string(),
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
/// counts in the paying checking account, in one transaction.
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
    open_on(session, paid_on)?;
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

/// Moves a purchase to the card's next statement (the one with the next due date): its
/// statement and budget change, its purchase date does not.
fn move_to_next_statement(session: &mut Session, params: &Value) -> Result<Value, EngineError> {
    let map = params::object(params, &["id"])?;
    let (mut entry, card) = card_purchase(session, map)?;
    let current = counted_cycle(session, &entry)?;
    let year = session.fiscal_year().ok_or(EngineError::NoFiscalYear)?;
    let next = statements(session)
        .into_iter()
        .filter(|s| s.card() == card && s.paid().is_none())
        .filter(|s| {
            year.calendar()
                .cycle_index_of(s.due())
                .is_some_and(|cycle| cycle > current)
        })
        .min_by_key(|s| s.due())
        .ok_or_else(|| invalid("abra antes a fatura seguinte deste cartão"))?;
    entry.statement = Some(next.id());
    year.check_entry(&entry)?;
    entry_open(session, &entry)?;
    write_entry(session, &entry, false)
}

/// An installment purchase: the plan and its parcels (`1/n` carries the leftover centavos),
/// parcel 1 on the purchase and parcel `k` on the first day of the `k − 1`-th cycle after it,
/// all written in one transaction.
fn add_installments(session: &mut Session, params: &Value) -> Result<Value, EngineError> {
    let map = params::object(
        params,
        &["section", "date", "description", "total", "count"],
    )?;
    let section = SectionId::new(params::uuid(map, "section")?);
    if card_of(session, section).is_none() {
        return Err(invalid("compras parceladas são de seções de cartão"));
    }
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
    let cycles = year.calendar().cycles();
    // The cycle the first parcel is paid in: the one after the purchase, or the first for a
    // purchase from the lead-in before the year.
    let first_paid = if year.calendar().in_lead_in(purchase) {
        if session.is_cycle_closed(0) {
            return Err(invalid(
                "o ciclo 1 está fechado; seus lançamentos não mudam",
            ));
        }
        0
    } else {
        open_on(session, purchase)?;
        cycle_of(session, purchase)?.saturating_add(1)
    };
    if first_paid >= cycles.len() {
        return Err(invalid(paid_next_year(purchase)));
    }
    let mut parcels = Vec::new();
    for (index, (installment, amount)) in plan.parcels()?.into_iter().enumerate() {
        // Parcel k is paid in cycle `first_paid + k - 1`, so it is dated at the start of the
        // cycle before. The parcels paid after this year are carried into the next one when it
        // starts.
        let Some(paid_in) = first_paid.checked_add(index) else {
            return Err(invalid("parcelas demais"));
        };
        if paid_in >= cycles.len() {
            break;
        }
        let on = if index == 0 {
            purchase
        } else {
            cycles
                .get(paid_in.saturating_sub(1))
                .map(|cycle| cycle.start())
                .ok_or_else(|| invalid("parcelas demais"))?
        };
        let mut parcel = Entry::planned(
            EntryId::new(session.new_id()?),
            section,
            on,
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
    let parcel_rows: Vec<Value> = parcels.iter().map(|p| rows.entry(p)).collect();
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
