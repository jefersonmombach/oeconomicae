#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unimplemented,
    clippy::todo,
    clippy::unreachable
)]

mod auth_cmds;
pub mod commands;

use std::fmt;

use oeconomicae_model::{AccountId, AccountKind, MoneyAccount};
use oeconomicae_money::{CurrencyCode, Money};
pub use oeconomicae_storage::{SupabaseAuthClient, SupabaseConfig, SupabaseSession};
/// Command params and results are JSON values.
pub use serde_json::Value;

use commands::CommandSpec;
use oeconomicae_time::YearMonth;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EngineError {
    UnknownCommand(String),
    CommandDisabled { id: String, reason: String },
    InvalidParams(String),
    SupabaseNotConfigured,
    Auth(String),
}

impl fmt::Display for EngineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownCommand(id) => write!(f, "comando desconhecido: {id}"),
            Self::CommandDisabled { id, reason } => {
                write!(f, "comando indisponível ({id}): {reason}")
            }
            Self::InvalidParams(msg) => write!(f, "parâmetros inválidos: {msg}"),
            Self::SupabaseNotConfigured => {
                write!(
                    f,
                    "Supabase não configurado (passe --config <arquivo>.properties)"
                )
            }
            Self::Auth(msg) => write!(f, "{msg}"),
        }
    }
}

impl std::error::Error for EngineError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OverviewSummary {
    pub active_period: YearMonth,
    pub account_count: usize,
    pub supabase_configured: bool,
    pub supabase_connected: bool,
    pub user_email: Option<String>,
    pub user_display_name: Option<String>,
}

/// Core session facade separating financial state from the UI shell.
#[derive(Debug, Clone)]
pub struct Session {
    accounts: Vec<MoneyAccount>,
    active_period: YearMonth,
    supabase_config: Option<SupabaseConfig>,
    supabase_session: Option<SupabaseSession>,
}

impl Default for Session {
    fn default() -> Self {
        Self::new()
    }
}

impl Session {
    pub fn new() -> Self {
        Self::with_supabase_config(None)
    }

    pub fn with_supabase_config(supabase_config: Option<SupabaseConfig>) -> Self {
        let brl = CurrencyCode::new("BRL", 2).unwrap_or_else(|_| unreachable_fallback_currency());
        let active_period = YearMonth::new(2026, 11).unwrap_or_else(|_| fallback_period());

        let accounts = vec![
            MoneyAccount {
                id: AccountId::from_u128(1),
                name: "Conta Corrente".to_string(),
                kind: AccountKind::Checking,
                opening_balance: Money::zero(brl),
            },
            MoneyAccount {
                id: AccountId::from_u128(2),
                name: "Cartão de Crédito".to_string(),
                kind: AccountKind::Card {
                    closing_day: 20,
                    due_day: 28,
                    paid_from: AccountId::from_u128(1),
                },
                opening_balance: Money::zero(brl),
            },
        ];

        Self {
            accounts,
            active_period,
            supabase_config,
            supabase_session: None,
        }
    }

    pub fn auth_client(&self) -> Result<SupabaseAuthClient, EngineError> {
        let config = self
            .supabase_config
            .clone()
            .ok_or(EngineError::SupabaseNotConfigured)?;
        Ok(SupabaseAuthClient::new(config))
    }

    pub fn set_supabase_session(&mut self, session: SupabaseSession) {
        self.supabase_session = Some(session);
    }

    pub(crate) fn sign_out(&mut self) {
        self.supabase_session = None;
    }

    pub fn accounts(&self) -> &[MoneyAccount] {
        &self.accounts
    }

    pub fn overview(&self) -> OverviewSummary {
        OverviewSummary {
            active_period: self.active_period,
            account_count: self.accounts.len(),
            supabase_configured: self.supabase_config.is_some(),
            supabase_connected: self.supabase_session.is_some(),
            user_email: self.supabase_session.as_ref().map(|s| s.email.clone()),
            user_display_name: self
                .supabase_session
                .as_ref()
                .and_then(|s| s.display_name.clone()),
        }
    }

    /// All registered commands.
    pub fn commands(&self) -> &'static [CommandSpec] {
        commands::registry()
    }

    /// `Ok` when the command exists and can run now; otherwise why not.
    pub fn check_enabled(&self, id: &str) -> Result<&'static CommandSpec, EngineError> {
        let spec = commands::find(id).ok_or_else(|| EngineError::UnknownCommand(id.to_string()))?;
        (spec.enabled)(self).map_err(|reason| EngineError::CommandDisabled {
            id: id.to_string(),
            reason,
        })?;
        Ok(spec)
    }

    /// Runs a registered command. Unknown ids, disabled commands and bad params return `Err`.
    pub fn dispatch(&mut self, id: &str, params: &Value) -> Result<Value, EngineError> {
        let spec = self.check_enabled(id)?;
        (spec.run)(self, params)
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
        assert!(!overview.supabase_configured);
        assert!(!overview.supabase_connected);
        assert_eq!(
            session.dispatch("nonexistent.cmd", &Value::Null),
            Err(EngineError::UnknownCommand("nonexistent.cmd".to_string()))
        );
    }

    #[test]
    fn session_tracks_supabase_config_and_sign_out() {
        let cfg = SupabaseConfig {
            url: "https://example.supabase.co".to_string(),
            anon_key: "anon-key".to_string(),
        };
        let mut session = Session::with_supabase_config(Some(cfg));
        assert!(session.auth_client().is_ok());
        session.set_supabase_session(SupabaseSession {
            access_token: "tok".to_string(),
            refresh_token: "ref".to_string(),
            user_id: "uid".to_string(),
            email: "user@example.com".to_string(),
            display_name: Some("Maria".to_string()),
        });
        assert!(session.overview().supabase_connected);
        assert_eq!(
            session.overview().user_email.as_deref(),
            Some("user@example.com")
        );
        assert_eq!(
            session.overview().user_display_name.as_deref(),
            Some("Maria")
        );
        assert!(session.dispatch("auth.signOut", &Value::Null).is_ok());
        assert!(!session.overview().supabase_connected);
        assert!(matches!(
            session.dispatch("auth.signOut", &Value::Null),
            Err(EngineError::CommandDisabled { .. })
        ));
    }
}
