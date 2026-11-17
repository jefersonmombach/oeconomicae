#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Overview,
    Accounts,
    Register,
    Budgets,
    Reports,
    Reconcile,
    Settings,
}

impl Screen {
    pub const ALL: &[Self] = &[
        Self::Overview,
        Self::Accounts,
        Self::Register,
        Self::Budgets,
        Self::Reports,
        Self::Reconcile,
        Self::Settings,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Overview => "Visão Geral",
            Self::Accounts => "Contas",
            Self::Register => "Lançamentos",
            Self::Budgets => "Orçamentos",
            Self::Reports => "Relatórios",
            Self::Reconcile => "Conciliação",
            Self::Settings => "Configurações",
        }
    }
}

/// Pure UI state owned by the `egui` shell (`docs/architecture.md`).
#[derive(Debug, Clone)]
pub struct UiState {
    pub active_screen: Screen,
    pub dark_mode: bool,
}

impl Default for UiState {
    fn default() -> Self {
        Self {
            active_screen: Screen::Overview,
            dark_mode: true,
        }
    }
}
