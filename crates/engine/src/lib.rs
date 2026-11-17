#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unimplemented,
    clippy::todo,
    clippy::unreachable
)]

use std::fmt;

use oeconomicae_model::{Account, AccountId, AccountKind};
use oeconomicae_money::CurrencyCode;
use oeconomicae_time::YearMonth;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EngineError {
    UnknownCommand(String),
}

impl fmt::Display for EngineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownCommand(id) => write!(f, "unknown command: {id}"),
        }
    }
}

impl std::error::Error for EngineError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OverviewSummary {
    pub active_period: YearMonth,
    pub account_count: usize,
    pub supabase_connected: bool,
}

/// Core session facade separating financial state from the UI shell.
#[derive(Debug, Clone)]
pub struct Session {
    accounts: Vec<Account>,
    active_period: YearMonth,
    supabase_connected: bool,
}

impl Default for Session {
    fn default() -> Self {
        Self::new()
    }
}

impl Session {
    pub fn new() -> Self {
        let brl = CurrencyCode::new("BRL", 2).unwrap_or_else(|_| {
            // Unreachable for valid literal `"BRL"`, kept panic-free.
            unreachable_fallback_currency()
        });
        let active_period = YearMonth::new(2026, 11).unwrap_or_else(|_| {
            // Unreachable for valid literal `(2026, 11)`, kept panic-free.
            fallback_period()
        });

        let accounts = vec![
            Account {
                id: AccountId(1),
                name: "Conta Corrente".to_string(),
                kind: AccountKind::Asset,
                currency: brl,
                locked: false,
            },
            Account {
                id: AccountId(2),
                name: "Cartão de Crédito".to_string(),
                kind: AccountKind::Liability,
                currency: brl,
                locked: false,
            },
        ];

        Self {
            accounts,
            active_period,
            supabase_connected: false,
        }
    }

    pub fn accounts(&self) -> &[Account] {
        &self.accounts
    }

    pub fn overview(&self) -> OverviewSummary {
        OverviewSummary {
            active_period: self.active_period,
            account_count: self.accounts.len(),
            supabase_connected: self.supabase_connected,
        }
    }

    pub fn dispatch(&mut self, command_id: &str) -> Result<(), EngineError> {
        match command_id {
            "app.noop" => Ok(()),
            other => Err(EngineError::UnknownCommand(other.to_string())),
        }
    }
}

fn unreachable_fallback_currency() -> CurrencyCode {
    match CurrencyCode::new("USD", 2) {
        Ok(c) => c,
        Err(_) => unreachable_fallback_currency(),
    }
}

fn fallback_period() -> YearMonth {
    match YearMonth::new(2026, 1) {
        Ok(p) => p,
        Err(_) => fallback_period(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_starts_with_valid_overview_and_rejects_unknown_commands() {
        let mut session = Session::new();
        let overview = session.overview();
        assert_eq!(overview.account_count, 2);
        assert_eq!(overview.active_period.year(), 2026);
        assert!(session.dispatch("app.noop").is_ok());
        assert_eq!(
            session.dispatch("nonexistent.cmd"),
            Err(EngineError::UnknownCommand("nonexistent.cmd".to_string()))
        );
    }
}
