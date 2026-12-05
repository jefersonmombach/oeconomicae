//! Commands on an operating fiscal year's records, as the cycle view uses them
//! (`docs/sheets/gemini.md` §2.4, §3.2): entries and "Executado", transfers, a section's budget
//! in a cycle, the recurring items of a cycle, and closing a cycle against the bank balance.
//! Each change is checked by the model and against closed cycles before one request writes it.

use oeconomicae_model::{
    AccountId, Budget, Entry, EntryId, Flow, SectionId, Settlement, Transfer, TransferId, YearState,
};
use oeconomicae_storage::Method;
use oeconomicae_time::{CivilDate, Cycle};
use serde_json::{Map, Value, json};

use crate::commands::CommandSpec;
use crate::params;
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
            "entry.add",
            "Novo lançamento",
            r#"{"section":uuid,"date":date,"description":string,"flow":"in"|"out","planned":decimal}"#,
            add_entry,
        ),
        spec(
            "entry.update",
            "Alterar lançamento",
            r#"{"id":uuid,"date":date,"description":string,"flow":"in"|"out","planned":decimal}"#,
            update_entry,
        ),
        spec(
            "entry.execute",
            "Marcar Executado",
            r#"{"id":uuid,"date":date}"#,
            execute_entry,
        ),
        spec(
            "entry.unexecute",
            "Desmarcar Executado",
            r#"{"id":uuid}"#,
            unexecute_entry,
        ),
        spec(
            "entry.remove",
            "Remover lançamento",
            r#"{"id":uuid}"#,
            remove_entry,
        ),
        spec(
            "transfer.add",
            "Nova transferência",
            r#"{"date":date,"from":uuid,"to":uuid,"amount":decimal}"#,
            add_transfer,
        ),
        spec(
            "transfer.remove",
            "Remover transferência",
            r#"{"id":uuid}"#,
            remove_transfer,
        ),
        spec(
            "budget.set",
            "Ajustar orçamento do ciclo",
            r#"{"section":uuid,"cycle":usize,"amount":decimal}"#,
            set_budget,
        ),
        spec(
            "cycle.addRecurring",
            "Gerar itens recorrentes",
            r#"{"cycle":usize}"#,
            add_recurring,
        ),
        CommandSpec {
            enabled: owner_operating,
            ..spec(
                "cycle.close",
                "Fechar ciclo",
                r#"{"cycle":usize,"account":uuid,"bankBalance":decimal,"reason"?:string}"#,
                close_cycle,
            )
        },
    ]
}

/// A year read from Supabase that is operating.
pub(crate) fn operating(session: &Session) -> Result<(), String> {
    session.ready_to_write()?;
    if session.year_id().is_none() {
        return Err("nenhum exercício carregado".to_string());
    }
    match session.fiscal_year().map(|year| year.state()) {
        Some(YearState::Operating) => Ok(()),
        Some(YearState::Configuring) => Err("inicie o exercício para lançar".to_string()),
        Some(YearState::Reopened) => Err(
            "o exercício está reaberto para ajustes; lance depois de retomar a operação"
                .to_string(),
        ),
        _ => Err("o exercício está encerrado".to_string()),
    }
}

/// An operating year, and the owner signed in (closing a cycle is the owner's).
fn owner_operating(session: &Session) -> Result<(), String> {
    operating(session)?;
    crate::year_cmds::owner(session)
}

pub(crate) fn invalid(message: impl Into<String>) -> EngineError {
    EngineError::InvalidParams(message.into())
}

/// The index of the cycle that holds `date`.
pub(crate) fn cycle_of(session: &Session, date: CivilDate) -> Result<usize, EngineError> {
    session
        .fiscal_year()
        .and_then(|year| year.calendar().cycle_index_of(date))
        .ok_or_else(|| invalid(format!("{} está fora do exercício", date.to_br_string())))
}

/// Refuses a change touching `date` when its cycle is closed.
pub(crate) fn open_on(session: &Session, date: CivilDate) -> Result<(), EngineError> {
    let cycle = cycle_of(session, date)?;
    if session.is_cycle_closed(cycle) {
        return Err(invalid(format!(
            "o ciclo {} está fechado; seus lançamentos não mudam",
            cycle.saturating_add(1)
        )));
    }
    Ok(())
}

/// Refuses a change to `entry` when its date or its settlement falls in a closed cycle. A card
/// purchase not yet paid is not locked by its purchase date: it counts in the cycle its
/// statement is paid in (the database applies the same rule).
pub(crate) fn entry_open(session: &Session, entry: &Entry) -> Result<(), EngineError> {
    let unpaid_card = !entry.is_settled()
        && settlement_of(session, entry.section)? == Settlement::OnStatementPayment;
    if !unpaid_card {
        open_on(session, entry.date)?;
    }
    if let Some(settled) = entry.settled() {
        open_on(session, settled.date)?;
    }
    Ok(())
}

fn cycle_param(session: &Session, map: &Map<String, Value>) -> Result<(usize, Cycle), EngineError> {
    let index: usize = params::integer(map, "cycle")?;
    session
        .fiscal_year()
        .and_then(|year| year.calendar().cycles().get(index).copied())
        .map(|cycle| (index, cycle))
        .ok_or_else(|| invalid("cycle: não existe neste exercício"))
}

pub(crate) fn settlement_of(
    session: &Session,
    section: SectionId,
) -> Result<Settlement, EngineError> {
    session
        .fiscal_year()
        .and_then(|year| year.config().section(section))
        .map(|s| s.settlement)
        .ok_or_else(|| invalid("section: não existe neste exercício"))
}

pub(crate) fn find_entry(
    session: &Session,
    map: &Map<String, Value>,
) -> Result<Entry, EngineError> {
    let id = EntryId::new(params::uuid(map, "id")?);
    session
        .year_data()
        .and_then(|data| data.entries.iter().find(|e| e.id == id))
        .cloned()
        .ok_or_else(|| invalid("id: lançamento inexistente"))
}

/// Writes `entry` (new or changed) and reloads the year.
pub(crate) fn write_entry(
    session: &mut Session,
    entry: &Entry,
    is_new: bool,
) -> Result<Value, EngineError> {
    let (rows, year) = session.row_writer()?;
    let row = rows.entry(entry);
    let write = if is_new {
        Write::Rest {
            method: Method::Post,
            table: "entries",
            query: Vec::new(),
            body: Some(row),
        }
    } else {
        Write::Rest {
            method: Method::Patch,
            table: "entries",
            query: vec![("id", format!("eq.{}", entry.id))],
            body: Some(fields(row)),
        }
    };
    session.begin_write(write, AfterWrite::Year(year))?;
    Ok(json!({"id": entry.id.to_string()}))
}

fn delete(session: &mut Session, table: &'static str, id: String) -> Result<Value, EngineError> {
    let (_, year) = session.row_writer()?;
    session.begin_write(
        Write::Rest {
            method: Method::Delete,
            table,
            query: vec![("id", format!("eq.{id}"))],
            body: None,
        },
        AfterWrite::Year(year),
    )?;
    Ok(Value::Null)
}

/// A row's own columns, without the keys that place it.
fn fields(row: Value) -> Value {
    match row {
        Value::Object(mut map) => {
            for key in ["id", "household_id", "fiscal_year_id"] {
                map.remove(key);
            }
            Value::Object(map)
        }
        other => other,
    }
}

fn flow(map: &Map<String, Value>) -> Result<Flow, EngineError> {
    params::choice(map, "flow", &[("in", Flow::In), ("out", Flow::Out)])
}

pub(crate) fn date(map: &Map<String, Value>, key: &str) -> Result<CivilDate, EngineError> {
    let text = map
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| invalid(format!("falta o campo {key}")))?;
    CivilDate::parse_iso(text).map_err(|err| invalid(format!("{key}: {err}")))
}

/// A new entry. In a section that settles immediately (Débito, Combustível) it counts in the
/// balance at once, at its date: the money has already left.
fn add_entry(session: &mut Session, params: &Value) -> Result<Value, EngineError> {
    let map = params::object(
        params,
        &["section", "date", "description", "flow", "planned"],
    )?;
    let section = SectionId::new(params::uuid(map, "section")?);
    let settlement = settlement_of(session, section)?;
    let mut entry = Entry::planned(
        EntryId::new(session.new_id()?),
        section,
        date(map, "date")?,
        params::text(map, "description")?,
        flow(map)?,
        params::money(map, "planned")?,
    )?;
    if settlement == Settlement::Immediate {
        entry.settle(entry.date, entry.planned)?;
    }
    paid_within_year(session, &entry)?;
    crate::card_cmds::attach_to_statement(session, &mut entry)?;
    let year = session.fiscal_year().ok_or(EngineError::NoFiscalYear)?;
    year.check_entry(&entry)?;
    entry_open(session, &entry)?;
    write_entry(session, &entry, true)
}

/// Changes an entry's date, description, flow or planned amount. Once settled, the actual
/// amount follows the planned one (in the spreadsheet `Realizado = se(Executado; Previsto)`);
/// a card entry settled by its statement payment does not change.
fn update_entry(session: &mut Session, params: &Value) -> Result<Value, EngineError> {
    let map = params::object(params, &["id", "date", "description", "flow", "planned"])?;
    let old = find_entry(session, map)?;
    let settlement = settlement_of(session, old.section)?;
    if settlement == Settlement::OnStatementPayment && old.is_settled() {
        return Err(invalid("a fatura deste lançamento já foi paga"));
    }
    let mut entry = Entry::planned(
        old.id,
        old.section,
        date(map, "date")?,
        params::text(map, "description")?,
        flow(map)?,
        params::money(map, "planned")?,
    )?;
    entry.statement = old.statement;
    entry.installment = old.installment;
    entry.checked = old.checked;
    if let Some(settled) = old.settled() {
        let at = if settlement == Settlement::Immediate {
            entry.date
        } else {
            settled.date
        };
        entry.settle(at, entry.planned)?;
    }
    let year = session.fiscal_year().ok_or(EngineError::NoFiscalYear)?;
    year.check_entry(&entry)?;
    entry_open(session, &old)?;
    entry_open(session, &entry)?;
    write_entry(session, &entry, false)
}

/// Refuses a card purchase that would be paid after the year ends (made in its last cycle): it
/// belongs to the next year, which takes it with its purchase date (in its lead-in).
pub(crate) fn paid_within_year(session: &Session, entry: &Entry) -> Result<(), EngineError> {
    if settlement_of(session, entry.section)? != Settlement::OnStatementPayment
        || entry.statement.is_some()
    {
        return Ok(());
    }
    let year = session.fiscal_year().ok_or(EngineError::NoFiscalYear)?;
    match oeconomicae_analytics::budget_cycle_for(year, entry.section, entry.date)? {
        Some(_) => Ok(()),
        None => Err(invalid(paid_next_year(entry.date))),
    }
}

/// Why a card purchase made on `date` is not recorded in the loaded year.
pub(crate) fn paid_next_year(date: CivilDate) -> String {
    format!(
        "uma compra no cartão em {} é paga no exercício seguinte; lance-a nele, com essa data",
        date.to_br_string()
    )
}

/// Ticks "Executado": the entry counts in the balance on `date`, at its planned amount.
fn execute_entry(session: &mut Session, params: &Value) -> Result<Value, EngineError> {
    let map = params::object(params, &["id", "date"])?;
    let mut entry = find_entry(session, map)?;
    if settlement_of(session, entry.section)? != Settlement::OnExecute {
        return Err(invalid(
            "só itens efetivados ao marcar Executado têm essa marca",
        ));
    }
    entry.settle(date(map, "date")?, entry.planned)?;
    entry_open(session, &entry)?;
    write_entry(session, &entry, false)
}

/// Unticks "Executado": the entry is planned again.
fn unexecute_entry(session: &mut Session, params: &Value) -> Result<Value, EngineError> {
    let map = params::object(params, &["id"])?;
    let mut entry = find_entry(session, map)?;
    if settlement_of(session, entry.section)? != Settlement::OnExecute || !entry.is_settled() {
        return Err(invalid("este item não está marcado como Executado"));
    }
    entry_open(session, &entry)?;
    entry.unsettle();
    write_entry(session, &entry, false)
}

fn remove_entry(session: &mut Session, params: &Value) -> Result<Value, EngineError> {
    let map = params::object(params, &["id"])?;
    let entry = find_entry(session, map)?;
    if settlement_of(session, entry.section)? == Settlement::OnStatementPayment
        && entry.is_settled()
    {
        return Err(invalid("a fatura deste lançamento já foi paga"));
    }
    entry_open(session, &entry)?;
    delete(session, "entries", entry.id.to_string())
}

fn add_transfer(session: &mut Session, params: &Value) -> Result<Value, EngineError> {
    let map = params::object(params, &["date", "from", "to", "amount"])?;
    let transfer = Transfer::new(
        TransferId::new(session.new_id()?),
        date(map, "date")?,
        AccountId::new(params::uuid(map, "from")?),
        AccountId::new(params::uuid(map, "to")?),
        params::money(map, "amount")?,
    )?;
    let year = session.fiscal_year().ok_or(EngineError::NoFiscalYear)?;
    year.check_transfer(&transfer)?;
    open_on(session, transfer.date())?;
    let (rows, year) = session.row_writer()?;
    session.begin_write(
        Write::Rest {
            method: Method::Post,
            table: "transfers",
            query: Vec::new(),
            body: Some(rows.transfer(&transfer)),
        },
        AfterWrite::Year(year),
    )?;
    Ok(json!({"id": transfer.id().to_string()}))
}

fn remove_transfer(session: &mut Session, params: &Value) -> Result<Value, EngineError> {
    let map = params::object(params, &["id"])?;
    let id = TransferId::new(params::uuid(map, "id")?);
    let transfer = session
        .year_data()
        .and_then(|data| data.transfers.iter().find(|t| t.id() == id))
        .copied()
        .ok_or_else(|| invalid("id: transferência inexistente"))?;
    open_on(session, transfer.date())?;
    delete(session, "transfers", id.to_string())
}

/// Sets a section's budget for one cycle, over the section's default.
fn set_budget(session: &mut Session, params: &Value) -> Result<Value, EngineError> {
    let map = params::object(params, &["section", "cycle", "amount"])?;
    let section = SectionId::new(params::uuid(map, "section")?);
    let (index, cycle) = cycle_param(session, map)?;
    let has_budget = session
        .fiscal_year()
        .and_then(|year| year.config().section(section))
        .ok_or_else(|| invalid("section: não existe neste exercício"))?
        .budget
        .is_some();
    if !has_budget {
        return Err(invalid("esta seção não tem controle de saldo"));
    }
    let budget = Budget::new(section, cycle.start(), params::money(map, "amount")?)?;
    if session.is_cycle_closed(index) {
        return Err(invalid(format!(
            "o ciclo {} está fechado",
            index.saturating_add(1)
        )));
    }
    let cycle_id = session
        .cycle_id(index)
        .ok_or_else(|| invalid("cycle: sem identificador"))?;
    let exists = session.year_data().is_some_and(|data| {
        data.budgets
            .iter()
            .any(|b| b.section() == section && b.cycle_start() == cycle.start())
    });
    let (rows, year) = session.row_writer()?;
    let write = if exists {
        Write::Rest {
            method: Method::Patch,
            table: "budgets",
            query: vec![
                ("cycle_id", format!("eq.{cycle_id}")),
                ("section_id", format!("eq.{section}")),
            ],
            body: Some(json!({"amount": budget.amount().to_decimal_string()})),
        }
    } else {
        Write::Rest {
            method: Method::Post,
            table: "budgets",
            query: Vec::new(),
            body: Some(rows.budget(session.new_id()?, &budget, cycle_id)),
        }
    };
    session.begin_write(write, AfterWrite::Year(year))?;
    Ok(Value::Null)
}

/// Adds, dated the cycle's first day, one planned entry for each recurring template that has
/// none in the cycle yet (same section and description), so running it twice adds nothing.
fn add_recurring(session: &mut Session, params: &Value) -> Result<Value, EngineError> {
    let map = params::object(params, &["cycle"])?;
    let (index, cycle) = cycle_param(session, map)?;
    if session.is_cycle_closed(index) {
        return Err(invalid(format!(
            "o ciclo {} está fechado",
            index.saturating_add(1)
        )));
    }
    let year = session
        .fiscal_year()
        .ok_or(EngineError::NoFiscalYear)?
        .clone();
    let existing = session
        .year_data()
        .map(|data| data.entries.clone())
        .unwrap_or_default();
    let mut new = Vec::new();
    for template in &year.config().templates {
        let present = existing.iter().any(|e| {
            e.section == template.section
                && e.description == template.description
                && cycle.contains(e.date)
        });
        if present {
            continue;
        }
        let mut entry = Entry::planned(
            EntryId::new(session.new_id()?),
            template.section,
            cycle.start(),
            template.description.clone(),
            template.flow,
            template.estimated,
        )?;
        if settlement_of(session, template.section)? == Settlement::Immediate {
            entry.settle(entry.date, entry.planned)?;
        }
        year.check_entry(&entry)?;
        new.push(entry);
    }
    if new.is_empty() {
        return Ok(json!({"added": 0}));
    }
    let (rows, year_id) = session.row_writer()?;
    let body = Value::Array(new.iter().map(|e| rows.entry(e)).collect());
    session.begin_write(
        Write::Rest {
            method: Method::Post,
            table: "entries",
            query: Vec::new(),
            body: Some(body),
        },
        AfterWrite::Year(year_id),
    )?;
    Ok(json!({"added": new.len()}))
}

/// Closes a cycle against the bank: the checking account's computed balance at the cycle's end
/// must match `bankBalance`, or the difference is recorded as an adjustment with `reason`.
/// Earlier cycles close first; a closed cycle is locked.
fn close_cycle(session: &mut Session, params: &Value) -> Result<Value, EngineError> {
    let map = params::object(params, &["cycle", "account", "bankBalance", "reason"])?;
    let (index, cycle) = cycle_param(session, map)?;
    let account = AccountId::new(params::uuid(map, "account")?);
    let bank = params::money(map, "bankBalance")?;
    let reason = match map.get("reason") {
        None | Some(Value::Null) => None,
        Some(_) => Some(params::text(map, "reason")?),
    };
    if session.is_cycle_closed(index) {
        return Err(invalid(format!(
            "o ciclo {} já está fechado",
            index.saturating_add(1)
        )));
    }
    if let Some(open) = (0..index).find(|earlier| !session.is_cycle_closed(*earlier)) {
        return Err(invalid(format!(
            "feche antes o ciclo {}",
            open.saturating_add(1)
        )));
    }
    let year = session.fiscal_year().ok_or(EngineError::NoFiscalYear)?;
    let is_checking = year.config().account(account).is_some_and(|a| !a.is_card());
    if !is_checking {
        return Err(invalid("account: escolha uma conta corrente"));
    }
    let data = session.year_data().ok_or(EngineError::NoFiscalYear)?;
    let computed = oeconomicae_analytics::balance(year, &data.records(), account, cycle.end())?;
    let difference = bank
        .checked_sub(computed)
        .map_err(oeconomicae_model::ModelError::from)?;
    if !difference.is_zero() && reason.is_none() {
        return Err(invalid(format!(
            "o saldo do banco difere do calculado (R$ {}) em R$ {}; informe o motivo para \
             registrar a diferença como ajuste",
            computed.to_br_string(),
            difference.to_br_string()
        )));
    }
    let cycle_id = session
        .cycle_id(index)
        .ok_or_else(|| invalid("cycle: sem identificador"))?;
    let (_, year_id) = session.row_writer()?;
    session.begin_write(
        Write::Rpc {
            function: "close_cycle",
            args: json!({
                "p_cycle": cycle_id.to_string(),
                "p_account": account.to_string(),
                "p_bank_balance": bank.to_decimal_string(),
                "p_reason": reason,
            }),
        },
        AfterWrite::Year(year_id),
    )?;
    Ok(json!({"difference": difference.to_decimal_string()}))
}
