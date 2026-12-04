#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unimplemented,
    clippy::todo,
    clippy::unreachable
)]

use std::fmt;

/// Errors returned by fixed-point monetary operations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MoneyError {
    InvalidCurrencyCode,
    CurrencyMismatch {
        expected: CurrencyCode,
        actual: CurrencyCode,
    },
    Overflow,
    /// `Money::split` was asked for zero parts or more than [`Money::MAX_SPLIT_PARTS`].
    InvalidSplit(u32),
    /// Text that is not a decimal amount in the currency's scale.
    InvalidDecimal,
}

impl fmt::Display for MoneyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidCurrencyCode => write!(f, "código de moeda ISO-4217 inválido"),
            Self::CurrencyMismatch { expected, actual } => {
                write!(f, "moeda diferente: esperado {expected}, veio {actual}")
            }
            Self::Overflow => write!(f, "valor grande demais"),
            Self::InvalidSplit(parts) => {
                write!(f, "não é possível dividir um valor em {parts} partes")
            }
            Self::InvalidDecimal => write!(f, "valor inválido"),
        }
    }
}

impl std::error::Error for MoneyError {}

/// Three-letter uppercase currency code and its decimal scale (e.g. JPY=0, BRL=2, BHD=3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CurrencyCode {
    code: [u8; 3],
    scale: u8,
}

impl CurrencyCode {
    /// The Brazilian real, the only currency the app works in (`AGENTS.md` rule 5).
    pub const BRL: Self = Self {
        code: *b"BRL",
        scale: 2,
    };

    pub fn new(code: &str, scale: u8) -> Result<Self, MoneyError> {
        let bytes = code.as_bytes();
        if bytes.len() != 3 || !bytes.iter().all(u8::is_ascii_uppercase) {
            return Err(MoneyError::InvalidCurrencyCode);
        }
        Ok(Self {
            code: [bytes[0], bytes[1], bytes[2]],
            scale,
        })
    }

    pub const fn as_str(&self) -> &str {
        // SAFETY-free: `code` is guaranteed ASCII uppercase by `CurrencyCode::new`.
        match std::str::from_utf8(&self.code) {
            Ok(s) => s,
            Err(_) => "XXX",
        }
    }

    pub const fn scale(self) -> u8 {
        self.scale
    }
}

impl fmt::Display for CurrencyCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Fixed-point monetary amount in minor units (`i128`, never `f32`/`f64` or `isize`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Money {
    minor: i128,
    currency: CurrencyCode,
}

impl Money {
    pub const fn new(minor: i128, currency: CurrencyCode) -> Self {
        Self { minor, currency }
    }

    pub const fn zero(currency: CurrencyCode) -> Self {
        Self { minor: 0, currency }
    }

    pub const fn minor(self) -> i128 {
        self.minor
    }

    pub const fn currency(self) -> CurrencyCode {
        self.currency
    }

    pub const fn is_zero(self) -> bool {
        self.minor == 0
    }

    pub fn checked_add(self, rhs: Self) -> Result<Self, MoneyError> {
        if self.currency != rhs.currency {
            return Err(MoneyError::CurrencyMismatch {
                expected: self.currency,
                actual: rhs.currency,
            });
        }
        let minor = self
            .minor
            .checked_add(rhs.minor)
            .ok_or(MoneyError::Overflow)?;
        Ok(Self {
            minor,
            currency: self.currency,
        })
    }

    pub fn checked_sub(self, rhs: Self) -> Result<Self, MoneyError> {
        if self.currency != rhs.currency {
            return Err(MoneyError::CurrencyMismatch {
                expected: self.currency,
                actual: rhs.currency,
            });
        }
        let minor = self
            .minor
            .checked_sub(rhs.minor)
            .ok_or(MoneyError::Overflow)?;
        Ok(Self {
            minor,
            currency: self.currency,
        })
    }

    /// Upper bound for [`Money::split`], so a hostile part count cannot allocate without limit.
    pub const MAX_SPLIT_PARTS: u32 = 1_000;

    /// Splits the amount into `parts` amounts that sum exactly to it. Every part gets the truncated
    /// quotient; the remainder (same sign as the amount) goes to the first part.
    pub fn split(self, parts: u32) -> Result<Vec<Self>, MoneyError> {
        if parts == 0 || parts > Self::MAX_SPLIT_PARTS {
            return Err(MoneyError::InvalidSplit(parts));
        }
        let divisor = i128::from(parts);
        let quotient = self.minor / divisor;
        let remainder = self.minor % divisor;
        let first = quotient
            .checked_add(remainder)
            .ok_or(MoneyError::Overflow)?;
        let mut out = Vec::with_capacity(usize::try_from(parts).unwrap_or(0));
        out.push(Self::new(first, self.currency));
        for _ in 1..parts {
            out.push(Self::new(quotient, self.currency));
        }
        Ok(out)
    }

    pub fn checked_neg(self) -> Result<Self, MoneyError> {
        let minor = self.minor.checked_neg().ok_or(MoneyError::Overflow)?;
        Ok(Self {
            minor,
            currency: self.currency,
        })
    }

    /// Longest decimal text accepted by [`Money::from_decimal_str`].
    pub const MAX_DECIMAL_CHARS: usize = 40;

    /// Parses decimal text such as `-1234.5` or `1234.50` (as PostgreSQL writes `NUMERIC`): an
    /// optional `-`, digits, and at most the currency's scale of decimals after a `.`.
    pub fn from_decimal_str(text: &str, currency: CurrencyCode) -> Result<Self, MoneyError> {
        if text.len() > Self::MAX_DECIMAL_CHARS {
            return Err(MoneyError::InvalidDecimal);
        }
        let (negative, digits) = match text.strip_prefix('-') {
            Some(rest) => (true, rest),
            None => (false, text),
        };
        let (whole, fraction) = digits.split_once('.').unwrap_or((digits, ""));
        let scale = usize::from(currency.scale());
        let all_digits = |part: &str| part.bytes().all(|b| b.is_ascii_digit());
        if whole.is_empty()
            || !all_digits(whole)
            || !all_digits(fraction)
            || fraction.len() > scale
            || (digits.contains('.') && fraction.is_empty())
        {
            return Err(MoneyError::InvalidDecimal);
        }
        let mut minor: i128 = 0;
        let padding = scale.saturating_sub(fraction.len());
        for byte in whole
            .bytes()
            .chain(fraction.bytes())
            .chain(std::iter::repeat_n(b'0', padding))
        {
            minor = minor
                .checked_mul(10)
                .and_then(|m| m.checked_add(i128::from(byte - b'0')))
                .ok_or(MoneyError::Overflow)?;
        }
        if negative {
            minor = minor.checked_neg().ok_or(MoneyError::Overflow)?;
        }
        Ok(Self { minor, currency })
    }

    /// The amount as decimal text with the currency's scale (`-1234.50`), the form PostgreSQL
    /// reads into `NUMERIC` without passing through floating point.
    pub fn to_decimal_string(self) -> String {
        let scale = u32::from(self.currency.scale());
        let sign = if self.minor < 0 { "-" } else { "" };
        let magnitude = self.minor.unsigned_abs();
        match 10_u128.checked_pow(scale) {
            Some(unit) if scale > 0 => format!(
                "{sign}{}.{:0width$}",
                magnitude / unit,
                magnitude % unit,
                width = usize::try_from(scale).unwrap_or(0)
            ),
            _ => format!("{sign}{magnitude}"),
        }
    }

    /// The amount as Brazilians write it, with thousand dots and a decimal comma (`-1.234,50`).
    /// The app's screens and messages show amounts this way.
    pub fn to_br_string(self) -> String {
        let decimal = self.to_decimal_string();
        let (sign, digits) = match decimal.strip_prefix('-') {
            Some(rest) => ("-", rest),
            None => ("", decimal.as_str()),
        };
        let (whole, fraction) = digits.split_once('.').unwrap_or((digits, ""));
        let mut text = String::with_capacity(decimal.len().saturating_add(whole.len() / 3));
        text.push_str(sign);
        for (index, digit) in whole.chars().enumerate() {
            if index > 0 && (whole.len() - index) % 3 == 0 {
                text.push('.');
            }
            text.push(digit);
        }
        if !fraction.is_empty() {
            text.push(',');
            text.push_str(fraction);
        }
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arithmetic_across_decimal_scales() {
        let scales = [("JPY", 0), ("BRL", 2), ("CLF", 4), ("BTC", 8)];
        for (code, scale) in scales {
            let cur = CurrencyCode::new(code, scale).unwrap();
            let a = Money::new(1500, cur);
            let b = Money::new(-500, cur);
            let sum = a.checked_add(b).unwrap();
            assert_eq!(sum.minor(), 1000);
            assert_eq!(sum.currency().scale(), scale);
        }
    }

    #[test]
    fn rejects_currency_mismatch_and_overflow() {
        let brl = CurrencyCode::new("BRL", 2).unwrap();
        let usd = CurrencyCode::new("USD", 2).unwrap();
        assert_eq!(
            Money::new(100, brl).checked_add(Money::new(100, usd)),
            Err(MoneyError::CurrencyMismatch {
                expected: brl,
                actual: usd
            })
        );
        assert_eq!(
            Money::new(i128::MAX, brl).checked_add(Money::new(1, brl)),
            Err(MoneyError::Overflow)
        );
        assert_eq!(
            Money::new(i128::MIN, brl).checked_neg(),
            Err(MoneyError::Overflow)
        );
    }

    #[test]
    fn split_keeps_the_total_with_the_remainder_on_the_first_part() {
        let brl = CurrencyCode::new("BRL", 2).unwrap();
        for (total, parts) in [
            (70_000, 10),
            (70_001, 10),
            (-70_001, 10),
            (1, 3),
            (0, 4),
            (99, 1),
        ] {
            let split = Money::new(total, brl).split(parts).unwrap();
            assert_eq!(split.len(), parts as usize);
            assert_eq!(split.iter().map(|m| m.minor()).sum::<i128>(), total);
            let rest = split.get(1).map_or(split[0].minor(), |m| m.minor());
            assert!(split.iter().skip(1).all(|m| m.minor() == rest));
            assert!((split[0].minor() - rest).abs() < i128::from(parts));
        }
        assert_eq!(
            Money::new(1, brl).split(0),
            Err(MoneyError::InvalidSplit(0))
        );
        assert_eq!(
            Money::new(1, brl).split(Money::MAX_SPLIT_PARTS + 1),
            Err(MoneyError::InvalidSplit(Money::MAX_SPLIT_PARTS + 1))
        );
    }

    #[test]
    fn decimal_text_round_trips_without_floating_point() {
        let brl = CurrencyCode::new("BRL", 2).unwrap();
        for (text, minor, written) in [
            ("1234.50", 123_450, "1234.50"),
            ("1234.5", 123_450, "1234.50"),
            ("1234", 123_400, "1234.00"),
            ("-0.01", -1, "-0.01"),
            ("0", 0, "0.00"),
            ("999999999999.99", 99_999_999_999_999, "999999999999.99"),
        ] {
            let money = Money::from_decimal_str(text, brl).unwrap();
            assert_eq!(money.minor(), minor, "{text}");
            assert_eq!(money.to_decimal_string(), written);
        }
        let jpy = CurrencyCode::new("JPY", 0).unwrap();
        assert_eq!(Money::new(-1500, jpy).to_decimal_string(), "-1500");
        assert_eq!(Money::from_decimal_str("1500", jpy).unwrap().minor(), 1500);
    }

    #[test]
    fn brazilian_text_groups_thousands_with_dots_and_uses_a_decimal_comma() {
        let brl = CurrencyCode::BRL;
        for (minor, written) in [
            (0, "0,00"),
            (5, "0,05"),
            (99_999, "999,99"),
            (123_456, "1.234,56"),
            (-1_250, "-12,50"),
            (-12_345_678, "-123.456,78"),
            (100_000_000, "1.000.000,00"),
        ] {
            assert_eq!(Money::new(minor, brl).to_br_string(), written);
        }
        let jpy = CurrencyCode::new("JPY", 0).unwrap();
        assert_eq!(Money::new(-1_234_567, jpy).to_br_string(), "-1.234.567");
        assert_eq!(
            Money::new(i128::MIN, brl).to_br_string(),
            "-1.701.411.834.604.692.317.316.873.037.158.841.057,28"
        );
    }

    #[test]
    fn rejects_text_that_is_not_an_amount() {
        let brl = CurrencyCode::new("BRL", 2).unwrap();
        for text in [
            "", "-", ".", "1.", ".5", "1.234", "1,50", "1e3", "+1", "--1", " 1", "1 ", "NaN",
            "0x10", "1.5.0", "١٢",
        ] {
            assert_eq!(
                Money::from_decimal_str(text, brl),
                Err(MoneyError::InvalidDecimal),
                "{text:?}"
            );
        }
        assert_eq!(
            Money::from_decimal_str(&"9".repeat(39), brl),
            Err(MoneyError::Overflow)
        );
        assert_eq!(
            Money::from_decimal_str(&"9".repeat(41), brl),
            Err(MoneyError::InvalidDecimal)
        );
        assert_eq!(
            Money::new(i128::MIN, brl).to_decimal_string(),
            "-1701411834604692317316873037158841057.28"
        );
    }

    #[test]
    fn the_brl_constant_is_the_validated_code() {
        assert_eq!(CurrencyCode::BRL, CurrencyCode::new("BRL", 2).unwrap());
        assert_eq!(CurrencyCode::BRL.as_str(), "BRL");
    }

    #[test]
    fn rejects_invalid_currency_code() {
        assert_eq!(
            CurrencyCode::new("brl", 2),
            Err(MoneyError::InvalidCurrencyCode)
        );
        assert_eq!(
            CurrencyCode::new("BR", 2),
            Err(MoneyError::InvalidCurrencyCode)
        );
    }
}
