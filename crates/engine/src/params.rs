//! Reading command params: a JSON object with known keys, each checked before anything runs.
//! Amounts are decimal text in reais (`"1234.56"`), dates `YYYY-MM-DD`, ids UUID text.

use oeconomicae_money::{CurrencyCode, Money};
use oeconomicae_time::{CivilDate, Cycle, FiscalYear};
use serde_json::{Map, Value};
use uuid::Uuid;

use crate::EngineError;

/// Most cycles a fiscal year may have.
pub const MAX_CYCLES: usize = 60;
/// Longest name or description accepted (the database allows 200 characters).
pub const MAX_TEXT_CHARS: usize = 200;

fn invalid(message: impl Into<String>) -> EngineError {
    EngineError::InvalidParams(message.into())
}

/// The params object, refusing keys outside `allowed`.
pub fn object<'a>(
    params: &'a Value,
    allowed: &[&str],
) -> Result<&'a Map<String, Value>, EngineError> {
    let map = params
        .as_object()
        .ok_or_else(|| invalid("esperado um objeto"))?;
    if let Some(key) = map.keys().find(|key| !allowed.contains(&key.as_str())) {
        return Err(invalid(format!(
            "campo desconhecido: {}",
            key.chars().take(40).collect::<String>()
        )));
    }
    Ok(map)
}

fn present<'a>(map: &'a Map<String, Value>, key: &str) -> Option<&'a Value> {
    map.get(key).filter(|value| !value.is_null())
}

fn required<'a>(map: &'a Map<String, Value>, key: &str) -> Result<&'a Value, EngineError> {
    present(map, key).ok_or_else(|| invalid(format!("falta o campo {key}")))
}

pub fn text(map: &Map<String, Value>, key: &str) -> Result<String, EngineError> {
    let value = required(map, key)?
        .as_str()
        .ok_or_else(|| invalid(format!("{key}: esperado texto")))?;
    let value = value.trim();
    if value.is_empty() || value.chars().count() > MAX_TEXT_CHARS {
        return Err(invalid(format!(
            "{key}: de 1 a {MAX_TEXT_CHARS} caracteres"
        )));
    }
    Ok(value.to_string())
}

/// One of `options`, given as `(text, value)` pairs.
pub fn choice<T: Copy>(
    map: &Map<String, Value>,
    key: &str,
    options: &[(&str, T)],
) -> Result<T, EngineError> {
    let value = required(map, key)?
        .as_str()
        .ok_or_else(|| invalid(format!("{key}: esperado texto")))?;
    options
        .iter()
        .find(|(name, _)| *name == value)
        .map(|(_, option)| *option)
        .ok_or_else(|| {
            let names: Vec<&str> = options.iter().map(|(name, _)| *name).collect();
            invalid(format!("{key}: use {}", names.join(", ")))
        })
}

pub fn boolean(map: &Map<String, Value>, key: &str) -> Result<bool, EngineError> {
    required(map, key)?
        .as_bool()
        .ok_or_else(|| invalid(format!("{key}: esperado verdadeiro ou falso")))
}

pub fn integer<T: TryFrom<i64>>(map: &Map<String, Value>, key: &str) -> Result<T, EngineError> {
    required(map, key)?
        .as_i64()
        .and_then(|n| T::try_from(n).ok())
        .ok_or_else(|| invalid(format!("{key}: número fora do intervalo")))
}

pub fn optional_integer<T: TryFrom<i64>>(
    map: &Map<String, Value>,
    key: &str,
) -> Result<Option<T>, EngineError> {
    present(map, key).map(|_| integer(map, key)).transpose()
}

pub fn uuid(map: &Map<String, Value>, key: &str) -> Result<Uuid, EngineError> {
    required(map, key)?
        .as_str()
        .and_then(|text| Uuid::parse_str(text).ok())
        .ok_or_else(|| invalid(format!("{key}: identificador inválido")))
}

pub fn optional_uuid(map: &Map<String, Value>, key: &str) -> Result<Option<Uuid>, EngineError> {
    present(map, key).map(|_| uuid(map, key)).transpose()
}

/// An amount in reais as decimal text.
pub fn money(map: &Map<String, Value>, key: &str) -> Result<Money, EngineError> {
    required(map, key)?
        .as_str()
        .and_then(|text| Money::from_decimal_str(text, CurrencyCode::BRL).ok())
        .ok_or_else(|| invalid(format!("{key}: valor inválido (use 1234.56)")))
}

pub fn optional_money(map: &Map<String, Value>, key: &str) -> Result<Option<Money>, EngineError> {
    present(map, key).map(|_| money(map, key)).transpose()
}

fn date(value: &Value, what: &str) -> Result<CivilDate, EngineError> {
    value
        .as_str()
        .and_then(|text| CivilDate::parse_iso(text).ok())
        .ok_or_else(|| invalid(format!("{what}: data inválida (use AAAA-MM-DD)")))
}

/// Fiscal year `label`'s calendar from `cycles`: `[{"start": date, "end": date}, ...]` in order.
pub fn calendar(
    map: &Map<String, Value>,
    label: i32,
    key: &str,
) -> Result<FiscalYear, EngineError> {
    let items = required(map, key)?
        .as_array()
        .ok_or_else(|| invalid(format!("{key}: esperada uma lista de ciclos")))?;
    if items.is_empty() || items.len() > MAX_CYCLES {
        return Err(invalid(format!("{key}: de 1 a {MAX_CYCLES} ciclos")));
    }
    let cycles = items
        .iter()
        .map(|item| {
            let item = object(item, &["start", "end"])?;
            let start = date(required(item, "start")?, "start")?;
            let end = date(required(item, "end")?, "end")?;
            Cycle::new(start, end).map_err(|err| invalid(err.to_string()))
        })
        .collect::<Result<Vec<_>, EngineError>>()?;
    FiscalYear::new(label, cycles).map_err(|err| invalid(err.to_string()))
}
