#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unimplemented,
    clippy::todo,
    clippy::unreachable
)]

pub mod accounts;
pub mod budgets;
pub mod card;
pub mod cycle;
pub mod cycle_list;
pub mod format;
pub mod forms;
pub mod health;
pub mod layout;
pub mod paste;
pub mod preferences;
pub mod print;
pub mod quick_entry;
pub mod reports;
pub mod settings;
pub mod state;
pub mod theme;
pub mod waiting;

use std::sync::Arc;
use std::time::Duration;

use health::{FileSaver, PageProbe};
use layout::Tab;
use oeconomicae_engine::{
    Clock, FontSize, HttpTransport, IdSource, OverviewSummary, Session, SessionEvent,
    SupabaseClient, SupabaseConfig, TokenStore, Value, json,
};
use paste::{ClipboardReader, PasteMenu};
use state::{AuthScreenState, Screen, UiState};
use theme::Tokens;

/// Startup configuration passed from the binary shell into `OeconomicaeApp`.
#[derive(Debug, Clone)]
pub struct AppLaunchConfig {
    pub supabase_config: Result<Option<SupabaseConfig>, String>,
    pub config_source_label: String,
    /// Shown on the login screen when Supabase is not configured: how to configure it on this
    /// platform.
    pub config_hint: String,
    /// Today's date in the user's time zone.
    pub clock: Arc<dyn Clock>,
    /// Ids for the rows the app creates.
    pub ids: Arc<dyn IdSource>,
    /// How the app reaches Supabase on this platform.
    pub transport: Arc<dyn HttpTransport>,
    /// Where the sign-in is remembered between runs; `None` keeps it only in memory.
    pub token_store: Option<Arc<dyn TokenStore>>,
    /// The address of the site the app came from, checked in Saúde; `None` when it came from
    /// none (the desktop build).
    pub site_url: Option<String>,
    /// Reads how the page does in the browser, for Saúde; `None` outside one.
    pub page_probe: Option<Arc<dyn PageProbe>>,
    /// Saves the backup exported in Saúde and the cycles printed in Ciclo as files; `None`
    /// leaves both out.
    pub file_saver: Option<Arc<dyn FileSaver>>,
    /// Reads the clipboard for the menu that pastes into a pressed field; `None` leaves the
    /// menu out (the desktop build, which pastes with the keyboard).
    pub clipboard: Option<Arc<dyn ClipboardReader>>,
    /// Load the synthetic demo household and skip sign-in (development only).
    pub demo: bool,
}

impl AppLaunchConfig {
    pub fn new(
        clock: Arc<dyn Clock>,
        ids: Arc<dyn IdSource>,
        transport: Arc<dyn HttpTransport>,
    ) -> Self {
        Self {
            supabase_config: Ok(None),
            config_source_label: "Nenhum arquivo .properties informado".to_string(),
            config_hint: String::new(),
            clock,
            ids,
            transport,
            token_store: None,
            site_url: None,
            page_probe: None,
            file_saver: None,
            clipboard: None,
            demo: false,
        }
    }
}

/// Top-level `eframe::App` shell for Oeconomicae.
pub struct OeconomicaeApp {
    session: Session,
    ui_state: UiState,
    page_probe: Option<Arc<dyn PageProbe>>,
    file_saver: Option<Arc<dyn FileSaver>>,
    paste_menu: Option<PasteMenu>,
    /// The theme whose colours the egui context has (`None` before the first frame).
    visuals_dark: Option<bool>,
    /// The zoom the egui context has for the chosen font size (`None` before the first frame).
    zoom: Option<f32>,
}

impl OeconomicaeApp {
    pub fn new(launch: AppLaunchConfig) -> Self {
        let mut ui_state = UiState {
            config_source_label: launch.config_source_label,
            config_hint: launch.config_hint,
            ..UiState::default()
        };

        let supabase_config = match launch.supabase_config {
            Ok(cfg) => cfg,
            Err(err) => {
                ui_state.config_error = Some(err);
                None
            }
        };

        let supabase = supabase_config
            .map(|config| SupabaseClient::new(config, Arc::clone(&launch.transport)));
        let mut session = Session::new(launch.clock, launch.ids, supabase);
        if let Some(url) = launch.site_url {
            session.set_site(launch.transport, url);
        }
        if launch.demo {
            match session.load_demo() {
                Ok(()) => ui_state.auth_state = AuthScreenState::LocalMode,
                Err(err) => ui_state.last_error = Some(err.to_string()),
            }
        } else if let Some(store) = launch.token_store {
            session.set_token_store(store);
        }

        Self {
            session,
            ui_state,
            page_probe: launch.page_probe,
            file_saver: launch.file_saver,
            paste_menu: launch.clipboard.map(PasteMenu::new),
            visuals_dark: None,
            zoom: None,
        }
    }

    /// Gives `ctx` the colours of the chosen theme, or of the system's while none is chosen,
    /// and the zoom of the chosen font size, when they are not applied yet.
    fn sync_visuals(&mut self, ctx: &egui::Context) {
        let zoom = preferences::scale(self.ui_state.font_size.unwrap_or(FontSize::Normal));
        if self.zoom != Some(zoom) {
            // The size is the user's preference; egui's own zoom keys would change it unsaved.
            ctx.options_mut(|options| options.zoom_with_keyboard = false);
            ctx.set_zoom_factor(zoom);
            self.zoom = Some(zoom);
        }
        let dark = self
            .ui_state
            .dark_mode
            .unwrap_or_else(|| ctx.system_theme() == Some(egui::Theme::Dark));
        if self.visuals_dark != Some(dark) {
            Tokens::for_theme(dark).apply_visuals(ctx, dark);
            self.visuals_dark = Some(dark);
        }
    }

    fn tokens(&self) -> Tokens {
        Tokens::for_theme(self.visuals_dark.unwrap_or(false))
    }

    /// The login screen's button that switches between the light and the dark theme (signed in,
    /// the theme is chosen in Preferências).
    fn theme_button(&mut self, ui: &mut egui::Ui) {
        let dark = self.visuals_dark.unwrap_or(false);
        let label = if dark { "Tema: Escuro" } else { "Tema: Claro" };
        if !ui.button(label).clicked() {
            return;
        }
        self.ui_state.dark_mode = Some(!dark);
        self.sync_visuals(&ui.ctx().clone());
        if self.session.overview().supabase_connected
            && let Err(err) = self
                .session
                .dispatch("profile.setTheme", &json!({ "dark": !dark }))
        {
            self.ui_state.last_error = Some(format!(
                "O tema não ficará salvo: {}",
                self.session.explain(&err)
            ));
        }
    }

    /// Signs in (`auth.signIn`) or creates the account (`auth.signUp`) with the typed e-mail
    /// and password.
    fn start_login(&mut self, command: &str) {
        let params = json!({
            "email": self.ui_state.login_email,
            "password": self.ui_state.login_password,
        });
        // The password leaves the UI with the request; it is not kept for a retry.
        self.ui_state.login_password.clear();
        self.ui_state.login_notice = None;
        match self.session.dispatch(command, &params) {
            Ok(_) => self.ui_state.login_error = None,
            Err(err) => self.ui_state.login_error = Some(err.to_string()),
        }
    }

    /// Applies finished requests; keeps repainting while one is on its way, and wakes up when
    /// the session has work due (a token refresh).
    fn poll_session(&mut self, ctx: &egui::Context) {
        for event in self.session.poll() {
            match event {
                SessionEvent::SignedIn => {
                    self.ui_state.login_error = None;
                    self.ui_state.auth_state = AuthScreenState::Authenticated;
                    self.ui_state.health.on_login = false;
                    self.ui_state.health.backup = None;
                    // The theme kept in the profile wins over this device's.
                    let overview = self.session.overview();
                    if let Some(dark) = overview.dark_theme {
                        self.ui_state.dark_mode = Some(dark);
                    }
                    if let Some(size) = overview.font_size {
                        self.ui_state.font_size = Some(size);
                    }
                }
                SessionEvent::SignInFailed(err) => self.ui_state.login_error = Some(err),
                SessionEvent::ConfirmationSent(email) => {
                    self.ui_state.login_error = None;
                    self.ui_state.login_notice = Some(format!(
                        "Conta criada. Enviamos um e-mail de confirmação para {email}; \
                         confirme e depois entre."
                    ));
                }
                SessionEvent::SignedOut(reason) => {
                    self.ui_state.login_error = Some(reason);
                    self.ui_state.auth_state = AuthScreenState::Login;
                }
                SessionEvent::NotRemembered(err) => {
                    self.ui_state.last_error =
                        Some(format!("O login não ficará salvo neste aparelho: {err}"));
                }
                // The top bar shows the loaded year, or that none is loaded.
                SessionEvent::YearLoaded(label) => {
                    self.ui_state.cycle.on_year_loaded(label);
                    self.ui_state.card.on_year_loaded(label);
                    self.ui_state.reports.on_year_loaded(label);
                    self.ui_state.quick_entry.on_year_loaded(label);
                    self.ui_state.accounts.on_year_loaded(label);
                    self.ui_state.budgets.on_year_loaded(label);
                }
                // Nothing to show yet: setting up comes first.
                SessionEvent::NoFiscalYear | SessionEvent::NoHousehold => {
                    self.ui_state.active_screen = Screen::Settings;
                }
                SessionEvent::Saved => {
                    self.ui_state.last_error = None;
                    self.ui_state.settings.on_saved();
                    self.ui_state.cycle.on_saved();
                    self.ui_state.card.on_saved();
                    self.ui_state.quick_entry.on_saved();
                }
                SessionEvent::SaveFailed(err) => {
                    let message = format!("Não foi possível salvar: {err}");
                    self.ui_state.settings.on_failed(message.clone());
                    self.ui_state.cycle.on_failed(message.clone());
                    self.ui_state.card.on_failed(message.clone());
                    self.ui_state.quick_entry.on_failed(message.clone());
                    self.ui_state.last_error = Some(message);
                }
                SessionEvent::PreferenceNotSaved(err) => {
                    self.ui_state.last_error =
                        Some(format!("A preferência não ficou salva: {err}"));
                }
                SessionEvent::BackupReady(backup) => {
                    let saved = self.file_saver.as_ref().map_or_else(
                        || Err("este aparelho não salva arquivos".to_string()),
                        |saver| {
                            saver
                                .save(&backup.file_name, "application/sql", backup.sql.as_bytes())
                                .map(|place| format!("Backup exportado: {place}"))
                        },
                    );
                    self.ui_state.health.backup = Some(saved);
                }
                SessionEvent::BackupFailed(err) => {
                    self.ui_state.health.backup = Some(Err(err));
                }
                SessionEvent::YearLoadFailed(err) => {
                    self.ui_state.last_error =
                        Some(format!("Não foi possível carregar o exercício: {err}"));
                }
            }
        }
        if self.session.is_busy() {
            ctx.request_repaint_after(Duration::from_millis(100));
        } else if let Some(seconds) = self.session.seconds_until_due() {
            ctx.request_repaint_after(Duration::from_secs(seconds.max(1)));
        }
    }

    fn render_login_screen(&mut self, ui: &mut egui::Ui, tokens: Tokens) {
        let overview = self.session.overview();
        let is_loading = overview.signing_in;

        egui::CentralPanel::default().show(ui, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space((ui.available_height() * 0.18).max(24.0));
                egui::Frame::group(ui.style())
                    .fill(tokens.bg_card)
                    .corner_radius(tokens.radius_md)
                    .inner_margin(egui::Margin::same(24))
                    .show(ui, |ui| {
                        ui.set_max_width(ui.available_width().min(420.0));
                        ui.heading("Oeconomicae");

                        ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                            if let Some(cfg_err) = &self.ui_state.config_error {
                                ui.add_space(6.0);
                                ui.colored_label(tokens.status_offline, cfg_err);
                            }

                            ui.add_space(12.0);
                            ui.label("E-mail");
                            let email_resp = ui.add_enabled(
                                !is_loading,
                                egui::TextEdit::singleline(&mut self.ui_state.login_email)
                                    .desired_width(f32::INFINITY)
                                    .hint_text("voce@exemplo.com"),
                            );

                            ui.add_space(8.0);
                            ui.label("Senha");
                            let pass_resp = ui.add_enabled(
                                !is_loading,
                                egui::TextEdit::singleline(&mut self.ui_state.login_password)
                                    .password(true)
                                    .desired_width(f32::INFINITY),
                            );

                            let enter_pressed = (email_resp.lost_focus() || pass_resp.lost_focus())
                                && ui.input(|i| i.key_pressed(egui::Key::Enter));

                            if let Some(err) = &self.ui_state.login_error {
                                ui.add_space(10.0);
                                ui.colored_label(tokens.status_offline, err);
                            }
                            if let Some(notice) = &self.ui_state.login_notice {
                                ui.add_space(10.0);
                                ui.colored_label(tokens.status_online, notice);
                            }

                            ui.add_space(16.0);
                            ui.horizontal(|ui| {
                                let btn_label = if is_loading {
                                    "Conectando..."
                                } else {
                                    "Entrar"
                                };
                                let submit = ui
                                    .add_enabled(
                                        !is_loading && overview.supabase_configured,
                                        egui::Button::new(btn_label),
                                    )
                                    .clicked();
                                if (submit || enter_pressed) && overview.supabase_configured {
                                    self.start_login("auth.signIn");
                                }
                                if ui
                                    .add_enabled(
                                        !is_loading && overview.supabase_configured,
                                        egui::Button::new("Criar conta"),
                                    )
                                    .on_hover_text(
                                        "Cria uma conta com este e-mail e senha. Para entrar \
                                         na família de alguém, use o e-mail convidado.",
                                    )
                                    .clicked()
                                {
                                    self.start_login("auth.signUp");
                                }

                                // A web page cannot close its browser tab.
                                if !cfg!(target_arch = "wasm32")
                                    && ui
                                        .add_enabled(!is_loading, egui::Button::new("Sair"))
                                        .clicked()
                                {
                                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                                }
                            });

                            if !overview.supabase_configured
                                && !self.ui_state.config_hint.is_empty()
                            {
                                ui.add_space(10.0);
                                ui.colored_label(tokens.text_muted, &self.ui_state.config_hint);
                            }
                        });
                    });
                ui.add_space(8.0);
                self.theme_button(ui);
                ui.add_space(4.0);
                // Within reach without signing in, for when signing in is what fails.
                if ui.button("Saúde do app").clicked() {
                    self.ui_state.health.on_login = true;
                }
            });
        });
    }

    fn health_screen(&mut self, ui: &mut egui::Ui, tokens: Tokens) {
        let page = self.page_probe.as_ref().map(|probe| probe.read());
        health::show(
            ui,
            &mut self.session,
            &mut self.ui_state.health,
            page.as_ref(),
            self.file_saver.is_some(),
            tokens,
        );
    }

    /// Draws one frame of the app into `ui`, the whole window.
    pub fn show(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        self.sync_visuals(&ctx);
        self.poll_session(&ctx);
        if self.session.waiting().is_some() {
            waiting::ignore_actions(&ctx);
        }
        self.deliver_paste(&ctx);
        self.screens(ui);
        let tokens = self.tokens();
        if let Some(menu) = &mut self.paste_menu {
            menu.show(&ctx, tokens);
        }
        // After the screens, so a change sent in this frame locks them from the next one on.
        if let Some(what) = self.session.waiting() {
            waiting::show(&ctx, what);
        }
    }

    /// Pastes what the clipboard answered, or shows why it could not, where the screen shows its
    /// errors.
    fn deliver_paste(&mut self, ctx: &egui::Context) {
        let Some(Err(err)) = self.paste_menu.as_ref().map(|menu| menu.deliver(ctx)) else {
            return;
        };
        if self.ui_state.auth_state == AuthScreenState::Login {
            self.ui_state.login_error = Some(err);
        } else {
            self.ui_state.last_error = Some(err);
        }
    }

    /// Signs out, or opens the login screen when nobody is signed in.
    fn account_button(&mut self, ui: &mut egui::Ui, overview: &OverviewSummary) {
        if !overview.supabase_connected {
            if ui.button("Entrar").clicked() {
                self.ui_state.more_open = false;
                self.ui_state.auth_state = AuthScreenState::Login;
            }
        } else if ui.button("Sair").clicked() {
            match self.session.dispatch("auth.signOut", &Value::Null) {
                Ok(_) => {
                    self.ui_state.last_error = None;
                    self.ui_state.more_open = false;
                    self.ui_state.auth_state = AuthScreenState::Login;
                }
                Err(err) => self.ui_state.last_error = Some(err.to_string()),
            }
        }
    }

    /// Mais, on a phone: the screens that are not in the bottom navigation, and the account.
    fn more_screen(&mut self, ui: &mut egui::Ui, overview: &OverviewSummary, tokens: Tokens) {
        egui::ScrollArea::vertical().show(ui, |ui| {
            let size = [ui.available_width(), layout::touch_height(ui, tokens)];
            for screen in layout::more_screens() {
                let selected = self.ui_state.active_screen == screen;
                let button = egui::Button::selectable(selected, screen.label());
                if ui.add_sized(size, button).clicked() {
                    self.ui_state.active_screen = screen;
                    self.ui_state.more_open = false;
                }
            }
            ui.separator();
            account_label(ui, overview, tokens);
            ui.scope(|ui| {
                ui.spacing_mut().interact_size.y = layout::touch_height(ui, tokens);
                self.account_button(ui, overview);
            });
        });
    }

    /// The bars of a phone: today's cycle at the top, the navigation at the bottom, and the
    /// last error, when there is one, above it.
    fn narrow_bars(&mut self, ui: &mut egui::Ui, overview: &OverviewSummary, tokens: Tokens) {
        egui::Panel::top("narrow_top_bar").show(ui, |ui| {
            year_label(ui, overview, tokens);
        });
        egui::Panel::bottom("bottom_nav").show(ui, |ui| {
            let screen = self.ui_state.active_screen;
            let current = if self.ui_state.more_open || !layout::TABS.contains(&screen) {
                Tab::More
            } else {
                Tab::Screen(screen)
            };
            match layout::bottom_nav(ui, current, tokens) {
                Some(Tab::Screen(screen)) => {
                    self.ui_state.active_screen = screen;
                    self.ui_state.more_open = false;
                }
                Some(Tab::More) => self.ui_state.more_open = true,
                None => {}
            }
        });
        if let Some(err) = &self.ui_state.last_error {
            egui::Panel::bottom("narrow_error").show(ui, |ui| {
                ui.colored_label(tokens.status_offline, err);
            });
        }
    }

    /// Draws the login screen, or the bars and the screen chosen in the sidebar.
    fn screens(&mut self, ui: &mut egui::Ui) {
        let tokens = self.tokens();

        if self.ui_state.auth_state == AuthScreenState::Login {
            if self.ui_state.health.on_login {
                egui::CentralPanel::default().show(ui, |ui| {
                    if ui.button("Voltar").clicked() {
                        self.ui_state.health.on_login = false;
                    }
                    ui.heading(Screen::Health.label());
                    ui.add_space(8.0);
                    self.health_screen(ui, tokens);
                });
            } else {
                self.render_login_screen(ui, tokens);
            }
            return;
        }

        let overview = self.session.overview();

        if layout::is_narrow(ui.ctx(), tokens) {
            self.narrow_bars(ui, &overview, tokens);
            if self.ui_state.more_open {
                egui::CentralPanel::default().show(ui, |ui| {
                    ui.heading(layout::MORE);
                    ui.add_space(8.0);
                    self.more_screen(ui, &overview, tokens);
                });
                return;
            }
        } else {
            self.ui_state.more_open = false;
            self.wide_bars(ui, &overview, tokens);
        }

        egui::CentralPanel::default().show(ui, |ui| {
            ui.heading(self.ui_state.active_screen.label());
            ui.add_space(8.0);
            match self.ui_state.active_screen {
                Screen::Cycle => {
                    cycle::show(
                        ui,
                        &mut self.session,
                        &mut self.ui_state.cycle,
                        self.file_saver.as_deref(),
                        tokens,
                    );
                }
                Screen::Card => {
                    card::show(ui, &mut self.session, &mut self.ui_state.card, tokens);
                }
                Screen::Reports => {
                    reports::show(ui, &self.session, &mut self.ui_state.reports, tokens);
                }
                Screen::Settings => {
                    settings::show(ui, &mut self.session, &mut self.ui_state.settings, tokens);
                }
                Screen::Entry => {
                    quick_entry::show(
                        ui,
                        &mut self.session,
                        &mut self.ui_state.quick_entry,
                        tokens,
                    );
                }
                Screen::Accounts => {
                    accounts::show(ui, &self.session, &mut self.ui_state.accounts, tokens);
                }
                Screen::Budgets => {
                    budgets::show(ui, &self.session, &mut self.ui_state.budgets, tokens)
                }
                Screen::Preferences => {
                    preferences::show(ui, &mut self.session, &mut self.ui_state, tokens);
                }
                Screen::Health => self.health_screen(ui, tokens),
            }
        });
    }

    /// The bars of a wide window: the title and the account at the top, the sidebar with the
    /// screens, and the status at the bottom.
    fn wide_bars(&mut self, ui: &mut egui::Ui, overview: &OverviewSummary, tokens: Tokens) {
        egui::Panel::top("top_bar").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.heading("Oeconomicae");
                ui.separator();
                year_label(ui, overview, tokens);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    self.account_button(ui, overview);
                    account_label(ui, overview, tokens);
                });
            });
        });

        egui::Panel::left("nav_sidebar")
            .exact_size(tokens.sidebar_width)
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
                if let Some(err) = &self.ui_state.last_error {
                    ui.separator();
                    ui.colored_label(tokens.status_offline, err);
                }
            });
        });
    }
}

/// The fiscal year and today's cycle, or why there is none.
fn year_label(ui: &mut egui::Ui, overview: &OverviewSummary, tokens: Tokens) {
    match (overview.fiscal_year, overview.current_cycle) {
        (Some(year), Some((index, cycle))) => {
            ui.label(format!(
                "Exercício {year} · {}",
                format::cycle(index, cycle)
            ));
        }
        (Some(year), None) => {
            ui.label(format!("Exercício {year} · hoje está fora dos ciclos"));
        }
        (None, _) if overview.loading_year => {
            ui.colored_label(tokens.text_muted, "Carregando o exercício...");
        }
        (None, _) => {
            ui.colored_label(tokens.text_muted, "Nenhum exercício carregado");
        }
    }
}

/// Who is signed in.
fn account_label(ui: &mut egui::Ui, overview: &OverviewSummary, tokens: Tokens) {
    if !overview.supabase_connected {
        ui.colored_label(tokens.status_offline, "Modo Local");
        return;
    }
    let label = match (
        overview.user_email.as_deref(),
        overview.user_display_name.as_deref(),
    ) {
        (Some(email), Some(name)) => format!("{email} ({name})"),
        (Some(email), None) => email.to_string(),
        (None, Some(name)) => name.to_string(),
        (None, None) => "Conectado".to_string(),
    };
    ui.colored_label(tokens.status_online, label);
}

impl eframe::App for OeconomicaeApp {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        if let Some(seconds) = frame.info().cpu_usage {
            self.ui_state.health.record_frame(seconds);
        }
        self.show(ui);
    }
}
