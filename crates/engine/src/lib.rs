#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unimplemented,
    clippy::todo,
    clippy::unreachable
)]

mod auth_cmds;
mod clock;
pub mod commands;
mod demo;

use std::fmt;
use std::sync::Arc;

pub use clock::{Clock, FixedClock};
use oeconomicae_analytics::{AnalyticsError, CycleTotals, Records};
use oeconomicae_model::{
    AccountId, Adjustment, Budget, Entry, FiscalYearBook, ModelError, MoneyAccount, Statement,
    Transfer,
};
pub use oeconomicae_storage::{SupabaseAuthClient, SupabaseConfig, SupabaseSession};
use oeconomicae_time::{CivilDate, Cycle};
/// Command params and results are JSON values.
pub use serde_json::Value;

use commands::CommandSpec;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EngineError {
    UnknownCommand(String),
    CommandDisabled {
        id: String,
        reason: String,
    },
    InvalidParams(String),
    SupabaseNotConfigured,
    Auth(String),
    /// No fiscal year is loaded.
    NoFiscalYear,
    Model(ModelError),
    Analytics(AnalyticsError),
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
            Self::NoFiscalYear => write!(f, "nenhum exercício carregado"),
            Self::Model(err) => write!(f, "{err}"),
            Self::Analytics(err) => write!(f, "{err}"),
        }
    }
}

impl std::error::Error for EngineError {}

impl From<ModelError> for EngineError {
    fn from(value: ModelError) -> Self {
        Self::Model(value)
    }
}

impl From<AnalyticsError> for EngineError {
    fn from(value: AnalyticsError) -> Self {
        Self::Analytics(value)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OverviewSummary {
    pub today: CivilDate,
    /// Label of the loaded fiscal year, if any.
    pub fiscal_year: Option<i32>,
    /// The cycle that holds today, if a fiscal year is loaded and contains it.
    pub current_cycle: Option<Cycle>,
    pub account_count: usize,
    pub supabase_configured: bool,
    pub supabase_connected: bool,
    pub user_email: Option<String>,
    pub user_display_name: Option<String>,
}

/// The records of the loaded fiscal year (loaded from storage once it exists, gaps G7).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct YearData {
    pub entries: Vec<Entry>,
    pub transfers: Vec<Transfer>,
    pub adjustments: Vec<Adjustment>,
    pub budgets: Vec<Budget>,
    pub statements: Vec<Statement>,
}

impl YearData {
    pub fn records(&self) -> Records<'_> {
        Records {
            entries: &self.entries,
            transfers: &self.transfers,
            adjustments: &self.adjustments,
            budgets: &self.budgets,
            statements: &self.statements,
        }
    }
}

/// Core session facade separating financial state from the UI shell.
#[derive(Debug, Clone)]
pub struct Session {
    clock: Arc<dyn Clock>,
    year: Option<(FiscalYearBook, YearData)>,
    supabase_config: Option<SupabaseConfig>,
    supabase_session: Option<SupabaseSession>,
}

impl Session {
    /// An empty session: no fiscal year until one is loaded.
    pub fn new(clock: Arc<dyn Clock>, supabase_config: Option<SupabaseConfig>) -> Self {
        Self {
            clock,
            year: None,
            supabase_config,
            supabase_session: None,
        }
    }

    /// Loads the synthetic demo household (`--demo`), with a fiscal year that holds today.
    pub fn load_demo(&mut self) -> Result<(), EngineError> {
        self.year = Some(demo::household(self.clock.today())?);
        Ok(())
    }

    pub fn today(&self) -> CivilDate {
        self.clock.today()
    }

    pub fn fiscal_year(&self) -> Option<&FiscalYearBook> {
        self.year.as_ref().map(|(year, _)| year)
    }

    pub fn year_data(&self) -> Option<&YearData> {
        self.year.as_ref().map(|(_, data)| data)
    }

    /// Index and dates of the cycle that holds today.
    pub fn current_cycle(&self) -> Option<(usize, Cycle)> {
        let calendar = self.fiscal_year()?.calendar();
        let today = self.today();
        let index = calendar.cycle_index_of(today)?;
        calendar.cycles().get(index).map(|c| (index, *c))
    }

    /// The cycle view's numbers for `account` in cycle `cycle`.
    pub fn cycle_totals(
        &self,
        account: AccountId,
        cycle: usize,
    ) -> Result<CycleTotals, EngineError> {
        let (year, data) = self.year.as_ref().ok_or(EngineError::NoFiscalYear)?;
        Ok(oeconomicae_analytics::cycle_totals(
            year,
            &data.records(),
            account,
            cycle,
        )?)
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

    /// Money accounts of the loaded fiscal year (none without one).
    pub fn accounts(&self) -> &[MoneyAccount] {
        self.fiscal_year()
            .map_or(&[], |year| year.config().accounts.as_slice())
    }

    pub fn overview(&self) -> OverviewSummary {
        OverviewSummary {
            today: self.today(),
            fiscal_year: self.fiscal_year().map(|y| y.calendar().label()),
            current_cycle: self.current_cycle().map(|(_, cycle)| cycle),
            account_count: self.accounts().len(),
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

#[cfg(test)]
mod tests {
    use super::*;

    fn clock(y: i32, m: u8, d: u8) -> Arc<dyn Clock> {
        Arc::new(FixedClock(CivilDate::new(y, m, d).unwrap()))
    }

    #[test]
    fn a_new_session_has_no_data_until_a_year_is_loaded() {
        let mut session = Session::new(clock(2026, 12, 2), None);
        let overview = session.overview();
        assert_eq!(overview.fiscal_year, None);
        assert_eq!(overview.current_cycle, None);
        assert_eq!(overview.account_count, 0);
        assert!(!overview.supabase_configured);
        assert_eq!(
            session.cycle_totals(AccountId::from_u128(1), 0),
            Err(EngineError::NoFiscalYear)
        );
        assert_eq!(
            session.dispatch("nonexistent.cmd", &Value::Null),
            Err(EngineError::UnknownCommand("nonexistent.cmd".to_string()))
        );
    }

    #[test]
    fn the_demo_year_holds_today_whatever_the_date() {
        for (y, m, d) in [(2026, 12, 2), (2026, 12, 24), (2027, 1, 1), (2024, 2, 29)] {
            let mut session = Session::new(clock(y, m, d), None);
            session.load_demo().unwrap();
            let today = CivilDate::new(y, m, d).unwrap();
            let (index, cycle) = session.current_cycle().unwrap();
            assert!(cycle.contains(today));
            assert_eq!(session.overview().account_count, 3);
            let totals = session
                .cycle_totals(AccountId::from_u128(1), index)
                .unwrap();
            assert!(totals.closing_actual > totals.carried_actual);
        }
    }

    #[test]
    fn session_tracks_supabase_config_and_sign_out() {
        let cfg = SupabaseConfig {
            url: "https://example.supabase.co".to_string(),
            anon_key: "anon-key".to_string(),
        };
        let mut session = Session::new(clock(2026, 12, 2), Some(cfg));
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
        assert!(session.dispatch("auth.signOut", &Value::Null).is_ok());
        assert!(!session.overview().supabase_connected);
        assert!(matches!(
            session.dispatch("auth.signOut", &Value::Null),
            Err(EngineError::CommandDisabled { .. })
        ));
    }
}
