#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Cycle,
    Card,
    Accounts,
    Register,
    Budgets,
    Reports,
    Reconcile,
    Settings,
}

impl Screen {
    pub const ALL: &[Self] = &[
        Self::Cycle,
        Self::Card,
        Self::Accounts,
        Self::Register,
        Self::Budgets,
        Self::Reports,
        Self::Reconcile,
        Self::Settings,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Cycle => "Ciclo",
            Self::Card => "Cartão",
            Self::Accounts => "Contas",
            Self::Register => "Lançamentos",
            Self::Budgets => "Orçamentos",
            Self::Reports => "Relatórios",
            Self::Reconcile => "Conciliação",
            Self::Settings => "Configurações",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuthScreenState {
    Login,
    LocalMode,
    Authenticated,
}

use crate::card::CardState;
use crate::cycle::CycleState;
use crate::reports::ReportsState;
use crate::settings::SettingsState;

/// Pure UI state owned by the `egui` shell (`docs/architecture.md`).
#[derive(Debug, Clone)]
pub struct UiState {
    pub active_screen: Screen,
    pub dark_mode: bool,
    pub auth_state: AuthScreenState,
    pub login_email: String,
    pub login_password: String,
    pub login_error: Option<String>,
    /// What the login screen tells after an account was created and awaits confirmation.
    pub login_notice: Option<String>,
    pub config_error: Option<String>,
    pub config_source_label: String,
    pub config_hint: String,
    /// Last command error, shown in the status bar until the next success.
    pub last_error: Option<String>,
    /// The Configurações screen's forms.
    pub settings: SettingsState,
    /// The Ciclo screen's choices and forms.
    pub cycle: CycleState,
    /// The Cartão screen's choices and forms.
    pub card: CardState,
    /// The Relatórios screen's period.
    pub reports: ReportsState,
}

impl Default for UiState {
    fn default() -> Self {
        Self {
            active_screen: Screen::Cycle,
            dark_mode: false,
            auth_state: AuthScreenState::Login,
            login_email: String::new(),
            login_password: String::new(),
            login_error: None,
            login_notice: None,
            config_error: None,
            last_error: None,
            settings: SettingsState::default(),
            cycle: CycleState::default(),
            card: CardState::default(),
            reports: ReportsState::default(),
            config_source_label: "Nenhum arquivo .properties informado".to_string(),
            config_hint: String::new(),
        }
    }
}
