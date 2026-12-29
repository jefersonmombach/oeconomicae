//! Household and fiscal-year commands: create the household, create a year with its cycles,
//! open a year, replace its cycles, start it, reopen it to adjust and resume it, close it for
//! good, copy it to the next year (`docs/sheets/gemini.md` §2.3, §3.1, §5).

use oeconomicae_model::{FiscalYearId, YearState};
use oeconomicae_time::FiscalYear;
use serde_json::{Value, json};

use crate::commands::{CommandSpec, no_params};
use crate::params;
use crate::{AfterWrite, EngineError, Session, Write};

/// Labels a fiscal year may have (the database's range).
const LABELS: std::ops::RangeInclusive<i32> = 2000..=9999;

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec {
            id: "household.create",
            label: "Criar família",
            menu: &[],
            shortcut: None,
            params: r#"{"name":string}"#,
            enabled: can_create_household,
            run: create_household,
        },
        CommandSpec {
            id: "year.create",
            label: "Novo exercício",
            menu: &[],
            shortcut: None,
            params: r#"{"label":i32,"cycles":[{"start":date,"end":date}]}"#,
            enabled: owner,
            run: create_year,
        },
        CommandSpec {
            id: "year.open",
            label: "Abrir exercício",
            menu: &[],
            shortcut: None,
            params: r#"{"id":uuid}"#,
            enabled: has_household,
            run: open_year,
        },
        CommandSpec {
            id: "year.setCycles",
            label: "Alterar ciclos",
            menu: &[],
            shortcut: None,
            params: r#"{"cycles":[{"start":date,"end":date}]}"#,
            enabled: configuring,
            run: set_cycles,
        },
        CommandSpec {
            id: "year.start",
            label: "Iniciar exercício",
            menu: &[],
            shortcut: None,
            params: "{}",
            enabled: not_started,
            run: start_year,
        },
        CommandSpec {
            id: "year.reopen",
            label: "Reabrir para ajustes",
            menu: &[],
            shortcut: None,
            params: "{}",
            enabled: can_reopen,
            run: reopen_year,
        },
        CommandSpec {
            id: "year.resume",
            label: "Retomar operação",
            menu: &[],
            shortcut: None,
            params: "{}",
            enabled: reopened,
            run: resume_year,
        },
        CommandSpec {
            id: "year.close",
            label: "Encerrar exercício",
            menu: &[],
            shortcut: None,
            params: "{}",
            enabled: can_close,
            run: close_year,
        },
        CommandSpec {
            id: "year.copyToNext",
            label: "Copiar para o próximo exercício",
            menu: &[],
            shortcut: None,
            params: r#"{"label":i32,"cycles":[{"start":date,"end":date}]}"#,
            enabled: owner_with_year,
            run: copy_to_next,
        },
    ]
}

fn can_create_household(session: &Session) -> Result<(), String> {
    session.ready_to_write()?;
    if session.household_id().is_some() {
        Err("a família já existe".to_string())
    } else {
        Ok(())
    }
}

fn has_household(session: &Session) -> Result<(), String> {
    session.ready_to_write()?;
    session
        .household_id()
        .map(|_| ())
        .ok_or_else(|| "crie a família primeiro".to_string())
}

/// The signed-in user owns the household: setting up fiscal years, closing cycles and managing
/// members are theirs (`docs/gaps.md` G13).
pub(crate) fn owner(session: &Session) -> Result<(), String> {
    has_household(session)?;
    if session.is_owner() {
        Ok(())
    } else {
        Err("só o dono da família pode fazer isso".to_string())
    }
}

fn owner_with_year(session: &Session) -> Result<(), String> {
    owner(session)?;
    session
        .year_id()
        .map(|_| ())
        .ok_or_else(|| "nenhum exercício carregado".to_string())
}

fn loaded_state(session: &Session) -> Result<YearState, String> {
    owner_with_year(session)?;
    session
        .fiscal_year()
        .map(|year| year.state())
        .ok_or_else(|| "nenhum exercício carregado".to_string())
}

/// A year read from Supabase whose configuration can change (configuring, or reopened to
/// adjust it), and the owner signed in.
pub(crate) fn configuring(session: &Session) -> Result<(), String> {
    match loaded_state(session)? {
        YearState::Configuring | YearState::Reopened => Ok(()),
        YearState::Operating | YearState::Closed => {
            Err("a configuração deste exercício está congelada".to_string())
        }
    }
}

/// A year that has never operated.
fn not_started(session: &Session) -> Result<(), String> {
    match loaded_state(session)? {
        YearState::Configuring => Ok(()),
        YearState::Reopened => Err("o exercício está reaberto: use Retomar operação".to_string()),
        YearState::Operating | YearState::Closed => Err("o exercício já começou".to_string()),
    }
}

/// An operating year whose label is this calendar year.
fn can_reopen(session: &Session) -> Result<(), String> {
    loaded_state(session)?;
    let mut book = session
        .fiscal_year()
        .cloned()
        .ok_or_else(|| "nenhum exercício carregado".to_string())?;
    book.reopen(session.today()).map_err(|err| err.to_string())
}

/// An operating year with every cycle closed.
fn can_close(session: &Session) -> Result<(), String> {
    loaded_state(session)?;
    let mut book = session
        .fiscal_year()
        .cloned()
        .ok_or_else(|| "nenhum exercício carregado".to_string())?;
    book.close(session.open_cycles())
        .map_err(|err| err.to_string())
}

fn reopened(session: &Session) -> Result<(), String> {
    match loaded_state(session)? {
        YearState::Reopened => Ok(()),
        _ => Err("o exercício não está reaberto".to_string()),
    }
}

fn create_household(session: &mut Session, params: &Value) -> Result<Value, EngineError> {
    let map = params::object(params, &["name"])?;
    let name = params::text(map, "name")?;
    session.begin_write(
        Write::Rpc {
            function: "create_household",
            args: json!({"p_name": name}),
        },
        AfterWrite::Household,
    )?;
    Ok(Value::Null)
}

fn label(map: &serde_json::Map<String, Value>) -> Result<i32, EngineError> {
    let label: i32 = params::integer(map, "label")?;
    if !LABELS.contains(&label) {
        return Err(EngineError::InvalidParams(format!(
            "label: de {} a {}",
            LABELS.start(),
            LABELS.end()
        )));
    }
    Ok(label)
}

/// Refuses a calendar that shares a label or any day with another year of the household.
fn check_against_other_years(
    session: &Session,
    calendar: &FiscalYear,
    except: Option<FiscalYearId>,
) -> Result<(), EngineError> {
    let (Some(start), Some(end)) = (calendar.start(), calendar.end()) else {
        return Ok(());
    };
    for other in session.years().iter().filter(|y| Some(y.id) != except) {
        if other.label == calendar.label() {
            return Err(EngineError::InvalidParams(format!(
                "já existe o exercício {}",
                other.label
            )));
        }
        let overlaps = other.calendar.as_ref().is_some_and(
            |c| matches!((c.start(), c.end()), (Some(s), Some(e)) if s <= end && start <= e),
        );
        if overlaps {
            return Err(EngineError::InvalidParams(format!(
                "os ciclos se sobrepõem aos do exercício {}",
                other.label
            )));
        }
    }
    Ok(())
}

/// `calendar`'s cycles as the database functions take them, each with a new id.
fn cycles_arg(session: &Session, calendar: &FiscalYear) -> Result<Value, EngineError> {
    let cycles = calendar
        .cycles()
        .iter()
        .map(|cycle| {
            Ok(json!({
                "id": session.new_id()?.to_string(),
                "start_date": cycle.start().to_string(),
                "end_date": cycle.end().to_string(),
            }))
        })
        .collect::<Result<Vec<_>, EngineError>>()?;
    Ok(Value::Array(cycles))
}

fn create_year(session: &mut Session, params: &Value) -> Result<Value, EngineError> {
    let map = params::object(params, &["label", "cycles"])?;
    let label = label(map)?;
    let calendar = params::calendar(map, label, "cycles")?;
    check_against_other_years(session, &calendar, None)?;
    let household = session
        .household_id()
        .ok_or_else(|| EngineError::InvalidParams("crie a família primeiro".to_string()))?;
    let id = FiscalYearId::new(session.new_id()?);
    let cycles = cycles_arg(session, &calendar)?;
    session.begin_write(
        Write::Rpc {
            function: "create_fiscal_year",
            args: json!({
                "p_household": household.to_string(),
                "p_year": id.to_string(),
                "p_label": label,
                "p_cycles": cycles,
            }),
        },
        AfterWrite::Year(id),
    )?;
    Ok(json!({"id": id.to_string()}))
}

fn open_year(session: &mut Session, params: &Value) -> Result<Value, EngineError> {
    let map = params::object(params, &["id"])?;
    let id = FiscalYearId::new(params::uuid(map, "id")?);
    let known = session
        .years()
        .iter()
        .any(|year| year.id == id && year.calendar.is_some());
    if !known {
        return Err(EngineError::InvalidParams(
            "exercício desconhecido ou sem ciclos".to_string(),
        ));
    }
    session.load_year(id);
    Ok(Value::Null)
}

fn set_cycles(session: &mut Session, params: &Value) -> Result<Value, EngineError> {
    let map = params::object(params, &["cycles"])?;
    let (_, id) = session.row_writer()?;
    let mut book = session
        .fiscal_year()
        .cloned()
        .ok_or(EngineError::NoFiscalYear)?;
    let calendar = params::calendar(map, book.calendar().label(), "cycles")?;
    check_against_other_years(session, &calendar, Some(id))?;
    // A closed cycle's records are locked, and so are its dates.
    for (index, cycle) in book.calendar().cycles().iter().enumerate() {
        if session.is_cycle_closed(index) && calendar.cycles().get(index) != Some(cycle) {
            return Err(EngineError::InvalidParams(format!(
                "o ciclo {} está fechado; suas datas não mudam",
                index.saturating_add(1)
            )));
        }
    }
    book.set_calendar(calendar.clone())?;
    // The cycles the year has keep their ids (their budgets and closing stay with them); the
    // others are new.
    let mut cycles = Vec::with_capacity(calendar.cycles().len());
    for (index, cycle) in calendar.cycles().iter().enumerate() {
        let cycle_id = match session.cycle_id(index) {
            Some(existing) => existing.to_string(),
            None => session.new_id()?.to_string(),
        };
        cycles.push(json!({
            "id": cycle_id,
            "start_date": cycle.start().to_string(),
            "end_date": cycle.end().to_string(),
        }));
    }
    let cycles = Value::Array(cycles);
    session.begin_write(
        Write::Rpc {
            function: "set_fiscal_year_cycles",
            args: json!({"p_year": id.to_string(), "p_cycles": cycles}),
        },
        AfterWrite::Year(id),
    )?;
    Ok(Value::Null)
}

fn start_year(session: &mut Session, params: &Value) -> Result<Value, EngineError> {
    no_params(params)?;
    let (_, id) = session.row_writer()?;
    let mut book = session
        .fiscal_year()
        .cloned()
        .ok_or(EngineError::NoFiscalYear)?;
    // The same checks the database makes, so the user learns what is missing at once.
    book.start()?;
    // What the year it was copied from hands over (its closing balances the database carries).
    let carry = crate::carry::carry_into(session, &book)?;
    let (rows, _) = session.row_writer()?;
    let plans: Vec<Value> = carry
        .plans
        .iter()
        .map(|(plan, continues)| rows.continued_installment_plan(plan, *continues))
        .collect();
    let parcels = carry
        .parcels
        .iter()
        .map(|p| Ok(rows.entry(p, crate::record_cmds::cycle_row(session, p.cycle)?)))
        .collect::<Result<Vec<Value>, EngineError>>()?;
    session.begin_write(
        Write::Rpc {
            function: "start_fiscal_year",
            args: json!({"p_year": id.to_string(), "p_plans": plans, "p_parcels": parcels}),
        },
        AfterWrite::Year(id),
    )?;
    Ok(Value::Null)
}

fn reopen_year(session: &mut Session, params: &Value) -> Result<Value, EngineError> {
    no_params(params)?;
    let (_, id) = session.row_writer()?;
    let mut book = session
        .fiscal_year()
        .cloned()
        .ok_or(EngineError::NoFiscalYear)?;
    book.reopen(session.today())?;
    session.begin_write(
        Write::Rpc {
            function: "reopen_fiscal_year",
            args: json!({"p_year": id.to_string()}),
        },
        AfterWrite::Year(id),
    )?;
    Ok(Value::Null)
}

fn resume_year(session: &mut Session, params: &Value) -> Result<Value, EngineError> {
    no_params(params)?;
    let (_, id) = session.row_writer()?;
    let mut book = session
        .fiscal_year()
        .cloned()
        .ok_or(EngineError::NoFiscalYear)?;
    // The same checks the database makes, so the user learns what is missing at once.
    book.resume()?;
    session.begin_write(
        Write::Rpc {
            function: "resume_fiscal_year",
            args: json!({"p_year": id.to_string()}),
        },
        AfterWrite::Year(id),
    )?;
    Ok(Value::Null)
}

/// Closes the year for good; the database checks again that every cycle is closed.
fn close_year(session: &mut Session, params: &Value) -> Result<Value, EngineError> {
    no_params(params)?;
    let (_, id) = session.row_writer()?;
    let mut book = session
        .fiscal_year()
        .cloned()
        .ok_or(EngineError::NoFiscalYear)?;
    book.close(session.open_cycles())?;
    session.begin_write(
        Write::Rpc {
            function: "close_fiscal_year",
            args: json!({"p_year": id.to_string()}),
        },
        AfterWrite::Year(id),
    )?;
    Ok(Value::Null)
}

fn copy_to_next(session: &mut Session, params: &Value) -> Result<Value, EngineError> {
    let map = params::object(params, &["label", "cycles"])?;
    let (_, from) = session.row_writer()?;
    let label = label(map)?;
    let calendar = params::calendar(map, label, "cycles")?;
    let book = session.fiscal_year().ok_or(EngineError::NoFiscalYear)?;
    // Starts the day after this year and has a later label.
    book.copy_for_next(calendar.clone())?;
    check_against_other_years(session, &calendar, None)?;
    let id = FiscalYearId::new(session.new_id()?);
    let cycles = cycles_arg(session, &calendar)?;
    session.begin_write(
        Write::Rpc {
            function: "copy_fiscal_year",
            args: json!({
                "p_from": from.to_string(),
                "p_year": id.to_string(),
                "p_label": label,
                "p_cycles": cycles,
            }),
        },
        AfterWrite::Year(id),
    )?;
    Ok(json!({"id": id.to_string()}))
}
