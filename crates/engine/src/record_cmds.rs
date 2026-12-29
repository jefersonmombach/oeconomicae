//! Commands on an operating fiscal year's records, as the cycle view uses them
//! (`docs/sheets/gemini.md` §2.4, §3.2): entries and "Executado", transfers, a section's budget
//! in a cycle, the recurring items of a cycle, and closing a cycle against the bank balance.
//! Each change is checked by the model and against closed cycles before one request writes it.
//! A record belongs to the cycle it is recorded in (`cycle`); its date only informs.

use oeconomicae_model::{
    AccountId, Budget, CycleId, Entry, EntryId, Flow, SectionId, Settlement, Transfer, TransferId,
    YearState,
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
            r#"{"section":uuid,"cycle":usize,"date":date,"description":string,"flow":"in"|"out","planned":decimal}"#,
            add_entry,
        ),
        spec(
            "entry.update",
            "Alterar lançamento",
            r#"{"id":uuid,"cycle":usize,"date":date,"description":string,"flow":"in"|"out","planned":decimal}"#,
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
            r#"{"cycle":usize,"date":date,"from":uuid,"to":uuid,"amount":decimal}"#,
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
            "Gerar lançamentos recorrentes",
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

/// Refuses a change to a record of cycle `cycle` when that cycle is closed (or not in the year).
pub(crate) fn open_cycle(session: &Session, cycle: usize) -> Result<(), EngineError> {
    session
        .fiscal_year()
        .ok_or(EngineError::NoFiscalYear)?
        .check_cycle(cycle)?;
    if session.is_cycle_closed(cycle) {
        return Err(invalid(format!(
            "o ciclo {} está fechado; seus lançamentos não mudam",
            cycle.saturating_add(1)
        )));
    }
    Ok(())
}

/// Refuses a change to `entry` when its cycle is closed (the database applies the same rule).
pub(crate) fn entry_open(session: &Session, entry: &Entry) -> Result<(), EngineError> {
    open_cycle(session, entry.cycle)
}

/// The row id of cycle `cycle`, which the database identifies records' cycles by.
pub(crate) fn cycle_row(session: &Session, cycle: usize) -> Result<CycleId, EngineError> {
    session
        .cycle_id(cycle)
        .ok_or_else(|| invalid("cycle: não existe neste exercício"))
}

pub(crate) fn cycle_param(
    session: &Session,
    map: &Map<String, Value>,
) -> Result<(usize, Cycle), EngineError> {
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
    let cycle = cycle_row(session, entry.cycle)?;
    let (rows, year) = session.row_writer()?;
    let row = rows.entry(entry, cycle);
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

/// A new entry in cycle `cycle`. In a section that settles immediately (Débito, Combustível) it
/// counts in the balance at once: the money has already left. A card purchase goes on the card's
/// statement of that cycle, when there is one.
fn add_entry(session: &mut Session, params: &Value) -> Result<Value, EngineError> {
    let map = params::object(
        params,
        &["section", "cycle", "date", "description", "flow", "planned"],
    )?;
    let section = SectionId::new(params::uuid(map, "section")?);
    let settlement = settlement_of(session, section)?;
    let (cycle, _) = cycle_param(session, map)?;
    let mut entry = Entry::planned(
        EntryId::new(session.new_id()?),
        section,
        cycle,
        date(map, "date")?,
        params::text(map, "description")?,
        flow(map)?,
        params::money(map, "planned")?,
    )?;
    if settlement == Settlement::Immediate {
        entry.settle(entry.date, entry.planned)?;
    }
    crate::card_cmds::attach_to_statement(session, &mut entry)?;
    let year = session.fiscal_year().ok_or(EngineError::NoFiscalYear)?;
    year.check_entry(&entry)?;
    entry_open(session, &entry)?;
    write_entry(session, &entry, true)
}

/// Changes an entry's cycle (between open cycles), date, description, flow or planned amount.
/// Once settled, the actual amount follows the planned one (in the spreadsheet `Realizado =
/// se(Executado; Previsto)`); a card entry settled by its statement payment does not change, and
/// one moved to another cycle goes on the card's statement of that cycle.
fn update_entry(session: &mut Session, params: &Value) -> Result<Value, EngineError> {
    let map = params::object(
        params,
        &["id", "cycle", "date", "description", "flow", "planned"],
    )?;
    let old = find_entry(session, map)?;
    let settlement = settlement_of(session, old.section)?;
    if settlement == Settlement::OnStatementPayment && old.is_settled() {
        return Err(invalid("a fatura deste lançamento já foi paga"));
    }
    let (cycle, _) = cycle_param(session, map)?;
    let mut entry = Entry::planned(
        old.id,
        old.section,
        cycle,
        date(map, "date")?,
        params::text(map, "description")?,
        flow(map)?,
        params::money(map, "planned")?,
    )?;
    entry.installment = old.installment;
    entry.checked = old.checked;
    if cycle == old.cycle {
        entry.statement = old.statement;
    } else {
        crate::card_cmds::attach_to_statement(session, &mut entry)?;
    }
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

/// Ticks "Executado": the entry counts in its cycle's balance at its planned amount; `date` says
/// when it was paid.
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
    let map = params::object(params, &["cycle", "date", "from", "to", "amount"])?;
    let (cycle, _) = cycle_param(session, map)?;
    let transfer = Transfer::new(
        TransferId::new(session.new_id()?),
        cycle,
        date(map, "date")?,
        AccountId::new(params::uuid(map, "from")?),
        AccountId::new(params::uuid(map, "to")?),
        params::money(map, "amount")?,
    )?;
    let year = session.fiscal_year().ok_or(EngineError::NoFiscalYear)?;
    year.check_transfer(&transfer)?;
    open_cycle(session, cycle)?;
    let cycle_id = cycle_row(session, cycle)?;
    let (rows, year) = session.row_writer()?;
    session.begin_write(
        Write::Rest {
            method: Method::Post,
            table: "transfers",
            query: Vec::new(),
            body: Some(rows.transfer(&transfer, cycle_id)),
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
    open_cycle(session, transfer.cycle())?;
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

/// Adds to the cycle, dated its first day, one planned entry for each recurring template that
/// has none in it yet (same section and description), so running it twice adds nothing. A card's
/// item goes on the card's statement of the cycle when it is open.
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
                && e.cycle == index
        });
        if present {
            continue;
        }
        let mut entry = Entry::planned(
            EntryId::new(session.new_id()?),
            template.section,
            index,
            cycle.start(),
            template.description.clone(),
            template.flow,
            template.estimated,
        )?;
        if settlement_of(session, template.section)? == Settlement::Immediate {
            entry.settle(entry.date, entry.planned)?;
        }
        crate::card_cmds::attach_to_open_statement(session, &mut entry);
        year.check_entry(&entry)?;
        new.push(entry);
    }
    if new.is_empty() {
        return Ok(json!({"added": 0}));
    }
    let cycle_id = cycle_row(session, index)?;
    let (rows, year_id) = session.row_writer()?;
    let body = Value::Array(new.iter().map(|e| rows.entry(e, cycle_id)).collect());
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

/// Closes a cycle against the bank: the checking account's computed balance through the cycle
/// must match `bankBalance`, or the difference is recorded as an adjustment with `reason`.
/// Earlier cycles close first, and the cycle's card purchases are paid (they could not be once
/// it is closed, and the next year would not start); a closed cycle is locked.
fn close_cycle(session: &mut Session, params: &Value) -> Result<Value, EngineError> {
    let map = params::object(params, &["cycle", "account", "bankBalance", "reason"])?;
    let (index, _) = cycle_param(session, map)?;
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
    let cards = session.cards_to_pay(index);
    if !cards.is_empty() {
        return Err(invalid(format!(
            "o ciclo {} tem compras no cartão ainda não pagas ({}); pague a fatura antes de \
             fechar o ciclo, ou mova ou exclua os itens que não são dela",
            index.saturating_add(1),
            cards.join(", ")
        )));
    }
    let year = session.fiscal_year().ok_or(EngineError::NoFiscalYear)?;
    let is_checking = year.config().account(account).is_some_and(|a| !a.is_card());
    if !is_checking {
        return Err(invalid("account: escolha uma conta corrente"));
    }
    let data = session.year_data().ok_or(EngineError::NoFiscalYear)?;
    let computed = oeconomicae_analytics::balance(year, &data.records(), account, index)?;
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
