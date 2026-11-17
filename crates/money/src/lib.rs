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
}

impl fmt::Display for MoneyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidCurrencyCode => write!(f, "invalid ISO-4217 currency code"),
            Self::CurrencyMismatch { expected, actual } => {
                write!(f, "currency mismatch: expected {expected}, got {actual}")
            }
            Self::Overflow => write!(f, "monetary arithmetic overflow"),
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

    pub fn checked_neg(self) -> Result<Self, MoneyError> {
        let minor = self.minor.checked_neg().ok_or(MoneyError::Overflow)?;
        Ok(Self {
            minor,
            currency: self.currency,
        })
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
