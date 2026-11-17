#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unimplemented,
    clippy::todo,
    clippy::unreachable
)]

pub mod state;
pub mod theme;

use oeconomicae_engine::Session;
use state::{Screen, UiState};
use theme::Tokens;

/// Top-level `eframe::App` shell for Oeconomicae.
pub struct OeconomicaeApp {
    session: Session,
    ui_state: UiState,
}

impl OeconomicaeApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let ui_state = UiState::default();
        let tokens = if ui_state.dark_mode {
            Tokens::dark()
        } else {
            Tokens::light()
        };
        tokens.apply_visuals(&cc.egui_ctx, ui_state.dark_mode);
        Self {
            session: Session::new(),
            ui_state,
        }
    }

    fn tokens(&self) -> Tokens {
        if self.ui_state.dark_mode {
            Tokens::dark()
        } else {
            Tokens::light()
        }
    }
}

impl eframe::App for OeconomicaeApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let tokens = self.tokens();
        let overview = self.session.overview();
        let ctx = ui.ctx().clone();

        egui::Panel::top("top_bar").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.heading("Oeconomicae");
                ui.separator();
                ui.label(format!("Período: {}", overview.active_period));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let theme_label = if self.ui_state.dark_mode {
                        "Tema: Escuro"
                    } else {
                        "Tema: Claro"
                    };
                    if ui.button(theme_label).clicked() {
                        self.ui_state.dark_mode = !self.ui_state.dark_mode;
                        self.tokens().apply_visuals(&ctx, self.ui_state.dark_mode);
                    }
                    let (sync_label, sync_color) = if overview.supabase_connected {
                        ("Supabase: Conectado", tokens.status_online)
                    } else {
                        ("Supabase: Modo Local", tokens.status_offline)
                    };
                    ui.colored_label(sync_color, sync_label);
                });
            });
        });

        egui::Panel::left("nav_sidebar")
            .default_size(tokens.sidebar_width)
            .resizable(false)
            .show(ui, |ui| {
                ui.add_space(6.0);
                for &screen in Screen::ALL {
                    let selected = self.ui_state.active_screen == screen;
                    if ui.selectable_label(selected, screen.label()).clicked() {
                        self.ui_state.active_screen = screen;
                    }
                }
            });

        egui::Panel::bottom("status_bar").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.colored_label(
                    tokens.text_muted,
                    format!("Contas ativas: {}", overview.account_count),
                );
                ui.separator();
                ui.colored_label(tokens.text_muted, "Paridade alvo: finanças_2026.xlsx");
            });
        });

        egui::CentralPanel::default().show(ui, |ui| {
            ui.heading(self.ui_state.active_screen.label());
            ui.add_space(8.0);
            match self.ui_state.active_screen {
                Screen::Overview => {
                    egui::Frame::group(ui.style())
                        .fill(tokens.bg_card)
                        .corner_radius(tokens.radius_md)
                        .show(ui, |ui| {
                            ui.label("Bem-vindo ao Oeconomicae.");
                            ui.colored_label(
                                tokens.text_muted,
                                "Núcleo financeiro Rust + egui/wgpu pronto para integrar contas, lançamentos, relatórios e Supabase.",
                            );
                        });
                }
                Screen::Accounts => {
                    for account in self.session.accounts() {
                        ui.horizontal(|ui| {
                            ui.label(&account.name);
                            ui.colored_label(tokens.text_muted, account.currency.as_str());
                        });
                    }
                }
                other => {
                    ui.colored_label(
                        tokens.text_muted,
                        format!("Tela `{}` em construção.", other.label()),
                    );
                }
            }
        });
    }
}
