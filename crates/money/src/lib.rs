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
}

impl fmt::Display for MoneyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidCurrencyCode => write!(f, "invalid ISO-4217 currency code"),
            Self::CurrencyMismatch { expected, actual } => {
                write!(f, "currency mismatch: expected {expected}, got {actual}")
            }
            Self::Overflow => write!(f, "monetary arithmetic overflow"),
            Self::InvalidSplit(parts) => write!(f, "cannot split an amount into {parts} parts"),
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
