//! Configuration commands for a fiscal year that is configuring or reopened to adjust it: money
//! accounts, sections and recurring templates (`docs/sheets/gemini.md` §2.1–2.3, §5). Each
//! change is applied to a copy of the configuration and checked by the model before it is
//! written (in a reopened year, also against what the records use); the year is reloaded after
//! the write.

use oeconomicae_model::{
    AccountId, AccountKind, Configuration, Direction, Flow, InUse, MoneyAccount, RecurringTemplate,
    Section, SectionDisplay, SectionId, Settlement, TemplateId, YearState,
};
use oeconomicae_storage::{Method, RowWriter};
use serde_json::{Map, Value, json};

use crate::commands::CommandSpec;
use crate::params;
use crate::year_cmds::configuring;
use crate::{AfterWrite, EngineError, Session, Write};

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec {
            id: "account.save",
            label: "Salvar conta",
            menu: &[],
            shortcut: None,
            params: r#"{"id"?:uuid,"name":string,"kind":"checking"|"card","closingDay"?:u8,"dueDay"?:u8,"paidFrom"?:uuid,"openingBalance":decimal}"#,
            enabled: configuring,
            run: save_account,
        },
        CommandSpec {
            id: "account.remove",
            label: "Remover conta",
            menu: &[],
            shortcut: None,
            params: r#"{"id":uuid}"#,
            enabled: configuring,
            run: remove_account,
        },
        CommandSpec {
            id: "section.save",
            label: "Salvar seção",
            menu: &[],
            shortcut: None,
            params: r#"{"id"?:uuid,"name":string,"order":u16,"display":"principalRows"|"subsheet","direction":"in"|"out"|"both","means":uuid,"settlement":"onExecute"|"immediate"|"onStatementPayment","budget"?:decimal,"installmentsAllowed":bool}"#,
            enabled: configuring,
            run: save_section,
        },
        CommandSpec {
            id: "section.remove",
            label: "Remover seção",
            menu: &[],
            shortcut: None,
            params: r#"{"id":uuid}"#,
            enabled: configuring,
            run: remove_section,
        },
        CommandSpec {
            id: "template.save",
            label: "Salvar lançamento recorrente",
            menu: &[],
            shortcut: None,
            params: r#"{"id"?:uuid,"section":uuid,"description":string,"flow":"in"|"out","estimated":decimal}"#,
            enabled: configuring,
            run: save_template,
        },
        CommandSpec {
            id: "template.remove",
            label: "Remover lançamento recorrente",
            menu: &[],
            shortcut: None,
            params: r#"{"id":uuid}"#,
            enabled: configuring,
            run: remove_template,
        },
    ]
}

/// The configuration the change applies to, and the writer for the year's rows.
fn editable(session: &Session) -> Result<(Configuration, RowWriter), EngineError> {
    configuring(session).map_err(|reason| EngineError::CommandDisabled {
        id: "config".to_string(),
        reason,
    })?;
    let (rows, _) = session.row_writer()?;
    let config = session
        .fiscal_year()
        .map(|year| year.config().clone())
        .ok_or(EngineError::NoFiscalYear)?;
    Ok((config, rows))
}

/// Checks a changed configuration: consistent, and in a reopened year keeping what the records
/// use as it was.
fn check(session: &Session, after: &Configuration) -> Result<(), EngineError> {
    after.check_consistent()?;
    let Some(book) = session.fiscal_year() else {
        return Err(EngineError::NoFiscalYear);
    };
    if book.state() != YearState::Reopened {
        return Ok(());
    }
    let before = book.config();
    let used = session.year_data().map_or_else(InUse::default, |data| {
        InUse::collect(
            before,
            &data.entries,
            &data.transfers,
            &data.adjustments,
            &data.budgets,
            &data.statements,
            &data.installment_plans,
        )
    });
    // Balances are computed, so a typed opening balance is corrected until the first cycle
    // closes (its close checks the balance against the bank). One carried from the previous
    // year is that year's closing, not typed.
    let first_open = !session.is_cycle_closed(0);
    used.check_change(before, after, |account| {
        first_open && !session.is_carried(account)
    })?;
    Ok(())
}

/// A row's own columns, without the keys that place it (used to update it in place).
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

/// Inserts `row` when `is_new`, otherwise updates the row with `id`; then reloads the year.
fn save_row(
    session: &mut Session,
    table: &'static str,
    id: String,
    is_new: bool,
    row: Value,
) -> Result<Value, EngineError> {
    let (_, year) = session.row_writer()?;
    let write = if is_new {
        Write::Rest {
            method: Method::Post,
            table,
            query: Vec::new(),
            body: Some(row),
        }
    } else {
        Write::Rest {
            method: Method::Patch,
            table,
            query: vec![("id", format!("eq.{id}"))],
            body: Some(fields(row)),
        }
    };
    session.begin_write(write, AfterWrite::Year(year))?;
    Ok(json!({"id": id}))
}

fn delete_row(
    session: &mut Session,
    table: &'static str,
    id: String,
) -> Result<Value, EngineError> {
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

/// The id given, which must exist, or a new one.
fn id_or_new<T>(
    session: &Session,
    map: &Map<String, Value>,
    exists: impl Fn(uuid::Uuid) -> bool,
    make: fn(uuid::Uuid) -> T,
) -> Result<(T, bool), EngineError> {
    match params::optional_uuid(map, "id")? {
        Some(id) if exists(id) => Ok((make(id), false)),
        Some(_) => Err(EngineError::InvalidParams(
            "id: não existe neste exercício".to_string(),
        )),
        None => Ok((make(session.new_id()?), true)),
    }
}

fn save_account(session: &mut Session, params: &Value) -> Result<Value, EngineError> {
    let map = params::object(
        params,
        &[
            "id",
            "name",
            "kind",
            "closingDay",
            "dueDay",
            "paidFrom",
            "openingBalance",
        ],
    )?;
    let (mut config, rows) = editable(session)?;
    let (id, is_new) = id_or_new(
        session,
        map,
        |id| config.account(AccountId::new(id)).is_some(),
        AccountId::new,
    )?;
    let closing: Option<u8> = params::optional_integer(map, "closingDay")?;
    let due: Option<u8> = params::optional_integer(map, "dueDay")?;
    let paid_from = params::optional_uuid(map, "paidFrom")?.map(AccountId::new);
    let kind = match params::choice(map, "kind", &[("checking", false), ("card", true)])? {
        false if closing.is_some() || due.is_some() || paid_from.is_some() => {
            return Err(EngineError::InvalidParams(
                "só cartões têm fechamento, vencimento e conta de pagamento".to_string(),
            ));
        }
        false => AccountKind::Checking,
        true => match (closing, due, paid_from) {
            (Some(closing_day), Some(due_day), Some(paid_from)) => AccountKind::Card {
                closing_day,
                due_day,
                paid_from,
            },
            _ => {
                return Err(EngineError::InvalidParams(
                    "um cartão precisa de closingDay, dueDay e paidFrom".to_string(),
                ));
            }
        },
    };
    let account = MoneyAccount {
        id,
        name: params::text(map, "name")?,
        kind,
        opening_balance: params::money(map, "openingBalance")?,
    };
    match config.accounts.iter_mut().find(|a| a.id == id) {
        Some(existing) => *existing = account.clone(),
        None => config.accounts.push(account.clone()),
    }
    check(session, &config)?;
    save_row(
        session,
        "money_accounts",
        id.to_string(),
        is_new,
        rows.account(&account),
    )
}

fn remove_account(session: &mut Session, params: &Value) -> Result<Value, EngineError> {
    let map = params::object(params, &["id"])?;
    let (mut config, _) = editable(session)?;
    let id = AccountId::new(params::uuid(map, "id")?);
    let before = config.accounts.len();
    config.accounts.retain(|a| a.id != id);
    if config.accounts.len() == before {
        return Err(EngineError::InvalidParams(
            "id: não existe neste exercício".to_string(),
        ));
    }
    // A section or card still using it makes the configuration inconsistent.
    check(session, &config)?;
    delete_row(session, "money_accounts", id.to_string())
}

fn save_section(session: &mut Session, params: &Value) -> Result<Value, EngineError> {
    let map = params::object(
        params,
        &[
            "id",
            "name",
            "order",
            "display",
            "direction",
            "means",
            "settlement",
            "budget",
            "installmentsAllowed",
        ],
    )?;
    let (mut config, rows) = editable(session)?;
    let (id, is_new) = id_or_new(
        session,
        map,
        |id| config.section(SectionId::new(id)).is_some(),
        SectionId::new,
    )?;
    let section = Section {
        id,
        name: params::text(map, "name")?,
        order: params::integer(map, "order")?,
        display: params::choice(
            map,
            "display",
            &[
                ("principalRows", SectionDisplay::PrincipalRows),
                ("subsheet", SectionDisplay::Subsheet),
            ],
        )?,
        direction: params::choice(
            map,
            "direction",
            &[
                ("in", Direction::In),
                ("out", Direction::Out),
                ("both", Direction::Both),
            ],
        )?,
        means: AccountId::new(params::uuid(map, "means")?),
        settlement: params::choice(
            map,
            "settlement",
            &[
                ("onExecute", Settlement::OnExecute),
                ("immediate", Settlement::Immediate),
                ("onStatementPayment", Settlement::OnStatementPayment),
            ],
        )?,
        budget: params::optional_money(map, "budget")?,
        installments_allowed: params::boolean(map, "installmentsAllowed")?,
    };
    match config.sections.iter_mut().find(|s| s.id == id) {
        Some(existing) => *existing = section.clone(),
        None => config.sections.push(section.clone()),
    }
    check(session, &config)?;
    save_row(
        session,
        "sections",
        id.to_string(),
        is_new,
        rows.section(&section),
    )
}

fn remove_section(session: &mut Session, params: &Value) -> Result<Value, EngineError> {
    let map = params::object(params, &["id"])?;
    let (mut config, _) = editable(session)?;
    let id = SectionId::new(params::uuid(map, "id")?);
    let before = config.sections.len();
    config.sections.retain(|s| s.id != id);
    if config.sections.len() == before {
        return Err(EngineError::InvalidParams(
            "id: não existe neste exercício".to_string(),
        ));
    }
    // Templates still in the section make the configuration inconsistent.
    check(session, &config)?;
    delete_row(session, "sections", id.to_string())
}

fn save_template(session: &mut Session, params: &Value) -> Result<Value, EngineError> {
    let map = params::object(
        params,
        &["id", "section", "description", "flow", "estimated"],
    )?;
    let (mut config, rows) = editable(session)?;
    let (id, is_new) = id_or_new(
        session,
        map,
        |id| config.templates.iter().any(|t| t.id == TemplateId::new(id)),
        TemplateId::new,
    )?;
    let template = RecurringTemplate {
        id,
        section: SectionId::new(params::uuid(map, "section")?),
        description: params::text(map, "description")?,
        flow: params::choice(map, "flow", &[("in", Flow::In), ("out", Flow::Out)])?,
        estimated: params::money(map, "estimated")?,
    };
    match config.templates.iter_mut().find(|t| t.id == id) {
        Some(existing) => *existing = template.clone(),
        None => config.templates.push(template.clone()),
    }
    check(session, &config)?;
    save_row(
        session,
        "recurring_templates",
        id.to_string(),
        is_new,
        rows.template(&template),
    )
}

fn remove_template(session: &mut Session, params: &Value) -> Result<Value, EngineError> {
    let map = params::object(params, &["id"])?;
    let (config, _) = editable(session)?;
    let id = TemplateId::new(params::uuid(map, "id")?);
    if !config.templates.iter().any(|t| t.id == id) {
        return Err(EngineError::InvalidParams(
            "id: não existe neste exercício".to_string(),
        ));
    }
    delete_row(session, "recurring_templates", id.to_string())
}
