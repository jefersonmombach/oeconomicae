//! Amounts, dates and cycles as Brazilians read and type them (`1.234,56`, `24/12/2026`,
//! `24/Dez a 23/Jan`), and typed text turned into the forms the engine takes (`1234.56`,
//! `2026-12-24`). The engine checks the values; this only translates the notation. The text
//! itself comes from `Money::to_br_string` and the `to_br_string` of `oeconomicae-time`, which
//! the engine's messages use too.

use oeconomicae_engine::{Authorship, Stamp};
use oeconomicae_money::Money;
use oeconomicae_time::{CivilDate, Cycle};

/// Longest amount or date text accepted from a field.
const MAX_INPUT_CHARS: usize = 32;

/// `money` as `1.234,56` (`-12,50` when negative).
pub fn amount(money: Money) -> String {
    money.to_br_string()
}

/// Typed amount text to the engine's decimal form: `1.234,56`, `1234,5`, `R$ 12`, `-0,99`, and
/// `12.50` (a dot followed by one or two digits, with no comma, is read as the decimal point).
pub fn parse_amount(text: &str) -> Result<String, String> {
    let invalid = || format!("valor inválido: “{}” (use 1.234,56)", text.trim());
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err("informe o valor (ex.: 1.234,56)".to_string());
    }
    if trimmed.chars().count() > MAX_INPUT_CHARS {
        return Err(invalid());
    }
    let trimmed = trimmed.strip_prefix("R$").unwrap_or(trimmed).trim_start();
    let (sign, body) = match trimmed.strip_prefix('-') {
        Some(rest) => ("-", rest.trim_start()),
        None => ("", trimmed),
    };
    let (whole, fraction) = match body.split_once(',') {
        Some((whole, fraction)) => (whole, fraction),
        None => match body.rsplit_once('.') {
            Some((whole, fraction))
                if (1..=2).contains(&fraction.len()) && !whole.contains('.') =>
            {
                (whole, fraction)
            }
            _ => (body, ""),
        },
    };
    let groups: Vec<&str> = whole.split('.').collect();
    let well_grouped = groups.len() == 1
        || (groups
            .first()
            .is_some_and(|first| (1..=3).contains(&first.len()))
            && groups.iter().skip(1).all(|group| group.len() == 3));
    let all_digits = |part: &str| part.bytes().all(|b| b.is_ascii_digit());
    let whole = groups.concat();
    if whole.is_empty()
        || !well_grouped
        || !all_digits(&whole)
        || !all_digits(fraction)
        || fraction.len() > 2
        || (body.contains(',') && fraction.is_empty())
    {
        return Err(invalid());
    }
    if fraction.is_empty() {
        Ok(format!("{sign}{whole}"))
    } else {
        Ok(format!("{sign}{whole}.{fraction}"))
    }
}

/// `date` as `24/12/2026`.
pub fn date(date: CivilDate) -> String {
    date.to_br_string()
}

/// A cycle in a picker: `Ciclo 1 · 24/Dez a 23/Jan`, numbered from 1 by `index`.
pub fn cycle(index: usize, cycle: Cycle) -> String {
    format!(
        "Ciclo {} · {}",
        index.saturating_add(1),
        cycle.to_br_string()
    )
}

/// Date text as it is typed, masked to `dd/mm/aaaa`: `06122027` becomes `06/12/2027`. A slash
/// goes in before the third and fifth digit; a slash typed after one digit pads it (`4/` is
/// `04/`); anything else, and digits past the year's four, are dropped.
pub fn mask_date(text: &str) -> String {
    let mut fields: Vec<String> = vec![String::new()];
    for c in text.chars() {
        let last = fields.len();
        let Some(field) = fields.last_mut() else {
            break;
        };
        if c.is_ascii_digit() {
            if last < 3 && field.len() == 2 {
                fields.push(c.to_string());
            } else if last < 3 || field.len() < 4 {
                field.push(c);
            }
        } else if c == '/' && last < 3 && !field.is_empty() {
            if field.len() == 1 {
                field.insert(0, '0');
            }
            fields.push(String::new());
        }
    }
    fields.join("/")
}

/// Typed date text (`24/12/2026`, `4/1/2027`, or `2026-12-24`) to `YYYY-MM-DD`.
pub fn parse_date(text: &str) -> Result<String, String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err("informe a data (dd/mm/aaaa)".to_string());
    }
    let invalid = || format!("data inválida: “{trimmed}” (use dd/mm/aaaa)");
    if trimmed.chars().count() > MAX_INPUT_CHARS {
        return Err(invalid());
    }
    let parts: Vec<&str> = trimmed.split('/').collect();
    let (day, month, year) = match parts.as_slice() {
        [day, month, year] => (*day, *month, *year),
        _ => {
            return CivilDate::parse_iso(trimmed)
                .map(|d| d.to_string())
                .map_err(|_| invalid());
        }
    };
    let number = |part: &str, len: std::ops::RangeInclusive<usize>| {
        if len.contains(&part.len()) && part.bytes().all(|b| b.is_ascii_digit()) {
            part.parse::<u16>().ok()
        } else {
            None
        }
    };
    let (Some(day), Some(month), Some(year)) = (
        number(day, 1..=2),
        number(month, 1..=2),
        number(year, 4..=4),
    ) else {
        return Err(invalid());
    };
    let day = u8::try_from(day).map_err(|_| invalid())?;
    let month = u8::try_from(month).map_err(|_| invalid())?;
    CivilDate::new(i32::from(year), month, day)
        .map(|d| d.to_string())
        .map_err(|_| invalid())
}

/// Who created an entry and who changed it last, one line each, as the hover over its row
/// reads.
pub fn authorship(authorship: &Authorship) -> String {
    let line = |verb: &str, stamp: &Stamp| match &stamp.by {
        Some(email) => format!("{verb} por {email} em {}", stamp.at.to_br_string()),
        None => format!("{verb} em {} (autor desconhecido)", stamp.at.to_br_string()),
    };
    let mut text = line("Criado", &authorship.created);
    if let Some(changed) = &authorship.changed {
        text.push('\n');
        text.push_str(&line("Alterado", changed));
    }
    text
}

/// A `mailto:` link (RFC 6068) to `to`, with `subject` and `body` filled in: what an e-mail
/// program opens as a message ready to send. Everything but letters, digits, `-._~` (and `@`
/// in the addresses) is percent-encoded as UTF-8, line breaks as `%0D%0A`.
pub fn mailto(to: &[&str], subject: &str, body: &str) -> String {
    fn encode(text: &str, keep: &[u8]) -> String {
        let mut out = String::with_capacity(text.len());
        for byte in text.bytes() {
            if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) || keep.contains(&byte) {
                out.push(char::from(byte));
            } else {
                out.push_str(&format!("%{byte:02X}"));
            }
        }
        out
    }
    let to: Vec<String> = to.iter().map(|address| encode(address, b"@")).collect();
    let body = body.replace("\r\n", "\n").replace('\n', "\r\n");
    format!(
        "mailto:{}?subject={}&body={}",
        to.join(","),
        encode(subject, b""),
        encode(&body, b"")
    )
}
