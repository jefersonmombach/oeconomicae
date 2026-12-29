#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Cycle,
    Entry,
    Card,
    Accounts,
    Budgets,
    Reports,
    Settings,
    Preferences,
    Health,
}

impl Screen {
    pub const ALL: &[Self] = &[
        Self::Cycle,
        Self::Entry,
        Self::Card,
        Self::Accounts,
        Self::Budgets,
        Self::Reports,
        Self::Settings,
        Self::Preferences,
        Self::Health,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Cycle => "Ciclo",
            Self::Entry => "Lançar",
            Self::Card => "Cartão",
            Self::Accounts => "Contas",
            Self::Budgets => "Orçamentos",
            Self::Reports => "Relatórios",
            Self::Settings => "Configurações",
            Self::Preferences => "Preferências",
            Self::Health => "Saúde",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuthScreenState {
    Login,
    LocalMode,
    Authenticated,
}

use crate::accounts::AccountsState;
use crate::budgets::BudgetsState;
use crate::card::CardState;
use crate::cycle::CycleState;
use crate::health::HealthState;
use crate::quick_entry::QuickEntryState;
use crate::reports::ReportsState;
use crate::settings::SettingsState;

/// Pure UI state owned by the `egui` shell (`docs/architecture.md`).
#[derive(Debug, Clone)]
pub struct UiState {
    pub active_screen: Screen,
    /// On a phone, the list of the other screens (Mais) is shown instead of `active_screen`.
    pub more_open: bool,
    /// The theme chosen (`true` for dark); `None` follows the system's until the user picks one
    /// or signs in with one kept in their profile.
    pub dark_mode: Option<bool>,
    /// The font size chosen; `None` is the normal size until the user picks one or signs in
    /// with one kept in their profile.
    pub font_size: Option<oeconomicae_engine::FontSize>,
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
    /// The Lançar screen's form.
    pub quick_entry: QuickEntryState,
    /// The Contas screen's account and period.
    pub accounts: AccountsState,
    /// The Orçamentos screen's cycle to communicate.
    pub budgets: BudgetsState,
    /// The Saúde screen's measurements.
    pub health: HealthState,
}

impl Default for UiState {
    fn default() -> Self {
        Self {
            active_screen: Screen::Cycle,
            more_open: false,
            dark_mode: None,
            font_size: None,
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
            quick_entry: QuickEntryState::default(),
            accounts: AccountsState::default(),
            budgets: BudgetsState::default(),
            health: HealthState::default(),
            config_source_label: "Nenhum arquivo .properties informado".to_string(),
            config_hint: String::new(),
        }
    }
}
