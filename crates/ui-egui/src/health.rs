//! Saúde: whether the servers the app depends on answer, and how fast, and how the app does in
//! this browser. Everything here is measured on this device and kept only while the app is open.
//! The backup of the database is exported here too.

use std::collections::VecDeque;
use std::fmt;
use std::time::Duration;

use oeconomicae_engine::{
    Check, Condition, HEALTH_INTERVAL_SECONDS, Service, ServiceHealth, Session, Value,
};
use oeconomicae_time::{CivilDate, LocalDateTime};

use crate::format;
use crate::layout;
use crate::theme::Tokens;

/// How many frames the drawing times are taken over.
const MAX_FRAMES: usize = 120;
/// What a 60 Hz screen leaves for each frame.
const FRAME_BUDGET_MILLIS: f32 = 16.7;

/// A bar of the history and the gap after it, in points, and the tallest bar.
const BAR_WIDTH: f32 = 2.0;
const BAR_STEP: f32 = 4.0;
const BAR_HEIGHT: f32 = 22.0;
/// How many checks the history has room for.
const BARS: u8 = 60;

/// Reads how the page is doing in the browser, right now.
pub trait PageProbe: fmt::Debug + Send + Sync {
    fn read(&self) -> PageHealth;
}

/// Saves a file the app made where the user finds it.
pub trait FileSaver: fmt::Debug + Send + Sync {
    /// Saves `contents`, of type `mime`, as `name` and says where it went (after "exportado:"),
    /// or why it could not.
    fn save(&self, name: &str, mime: &str, contents: &[u8]) -> Result<String, String>;
}

/// What the browser tells about the page; `None` where it does not say.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PageHealth {
    /// Whether the browser believes it has a network.
    pub online: Option<bool>,
    /// From opening the page to the first byte of it.
    pub first_byte_millis: Option<u64>,
    /// From opening the page to the app being drawn.
    pub ready_millis: Option<u64>,
    /// How the app's program (the WebAssembly) came.
    pub program: Option<Download>,
    pub memory_bytes: Option<u64>,
    /// When the page was published, as the browser writes it (`12/29/2026 16:24:11`, local
    /// time).
    pub last_modified: Option<String>,
    pub user_agent: Option<String>,
    /// What draws the app: WebGPU or WebGL.
    pub graphics: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Download {
    /// Bytes that crossed the network; few or none when the browser had it in its cache.
    pub transferred: u64,
    /// Size of the file as the server sends it (compressed).
    pub size: u64,
    pub millis: u64,
}

/// The Saúde screen's own measurements.
#[derive(Debug, Clone, Default)]
pub struct HealthState {
    /// Shown over the login screen, for when signing in is what fails.
    pub on_login: bool,
    /// How long the last frames took to draw, in milliseconds, oldest first.
    frames: VecDeque<f32>,
    /// How the last backup ended: where it was saved, or why it failed.
    pub backup: Option<Result<String, String>>,
}

impl HealthState {
    pub fn record_frame(&mut self, seconds: f32) {
        if !seconds.is_finite() {
            return;
        }
        if self.frames.len() >= MAX_FRAMES {
            self.frames.pop_front();
        }
        self.frames.push_back(seconds * 1000.0);
    }

    /// The average and the longest time to draw a frame, in milliseconds.
    pub fn frame_millis(&self) -> Option<(f32, f32)> {
        let count = u16::try_from(self.frames.len()).ok().filter(|n| *n > 0)?;
        let total: f32 = self.frames.iter().sum();
        let longest = self.frames.iter().copied().fold(0.0, f32::max);
        Some((total / f32::from(count), longest))
    }
}

pub const fn service_name(service: Service) -> &'static str {
    match service {
        Service::Site => "Site (GitHub Pages)",
        Service::Auth => "Login (Supabase)",
        Service::Database => "Banco de dados (Supabase)",
    }
}

pub const fn condition_name(condition: Condition) -> &'static str {
    match condition {
        Condition::Unknown => "Verificando...",
        Condition::Good => "No ar",
        Condition::Slow => "Lento",
        Condition::Failing => "Com falha",
    }
}

/// `98% (59 de 60)`: the share of checks answered well, rounded down so that 100% means all.
pub fn availability(health: &ServiceHealth) -> Option<String> {
    let (answered, total) = (health.answered(), health.checks().len());
    let percent = answered.checked_mul(100)?.checked_div(total)?;
    Some(format!("{percent}% ({answered} de {total})"))
}

/// The browser a user agent names, with its main version: `Chrome 143`.
pub fn browser_name(user_agent: &str) -> Option<String> {
    // Most browsers also claim to be Chrome and Safari, so the specific names come first.
    [
        ("Edg/", "Edge"),
        ("EdgA/", "Edge"),
        ("EdgiOS/", "Edge"),
        ("OPR/", "Opera"),
        ("SamsungBrowser/", "Samsung Internet"),
        ("FxiOS/", "Firefox"),
        ("Firefox/", "Firefox"),
        ("CriOS/", "Chrome"),
        ("Chrome/", "Chrome"),
        ("Version/", "Safari"),
    ]
    .into_iter()
    .find_map(|(mark, name)| {
        let (_, rest) = user_agent.split_once(mark)?;
        let version: String = rest
            .chars()
            .take_while(char::is_ascii_digit)
            .take(6)
            .collect();
        (!version.is_empty()).then(|| format!("{name} {version}"))
    })
}

/// The browser's `document.lastModified` (`12/29/2026 16:24:11`) as `29/12/2026 16:24`.
pub fn published_at(last_modified: &str) -> Option<String> {
    let (date, time) = last_modified.split_once(' ')?;
    let mut date = date.splitn(3, '/');
    let month = date.next()?.parse().ok()?;
    let day = date.next()?.parse().ok()?;
    let year = date.next()?.parse().ok()?;
    let mut time = time.split(':');
    let at = LocalDateTime {
        date: CivilDate::new(year, month, day).ok()?,
        hour: time.next()?.parse().ok().filter(|hour| *hour < 24)?,
        minute: time.next()?.parse().ok().filter(|minute| *minute < 60)?,
    };
    Some(at.to_br_string())
}

/// How the program came: from the network, with its size and time, or from the cache.
pub fn download_text(download: Download) -> String {
    let size = format::bytes(download.size);
    if download.transferred < download.size {
        format!("{size}, do cache do navegador")
    } else {
        format!("{size} em {}", format::millis(download.millis))
    }
}

pub fn show(
    ui: &mut egui::Ui,
    session: &mut Session,
    state: &mut HealthState,
    page: Option<&PageHealth>,
    can_save_files: bool,
    tokens: Tokens,
) {
    keep_checking(ui.ctx(), session);
    let narrow = layout::is_narrow(ui.ctx(), tokens);
    let width = ui.available_width();
    egui::ScrollArea::both().show(ui, |ui| {
        if narrow {
            ui.set_max_width(width);
        }
        ui.horizontal_wrapped(|ui| {
            let ready = session.check_enabled("health.check").is_ok();
            if ui
                .add_enabled(ready, egui::Button::new("Verificar agora"))
                .clicked()
            {
                // Enabled just above, so it starts; its outcomes show in the table.
                let _ = session.dispatch("health.check", &Value::Null);
            }
            ui.colored_label(
                tokens.text_muted,
                format!(
                    "Com esta tela aberta, verifica a cada {HEALTH_INTERVAL_SECONDS} segundos. \
                     As medidas são deste aparelho e somem ao fechar o app."
                ),
            );
        });
        ui.add_space(10.0);
        card(ui, tokens, "Servidor", |ui| {
            if narrow {
                server_list(ui, session, tokens);
            } else {
                servers(ui, session, tokens);
            }
            failures(ui, session, tokens);
        });
        ui.add_space(10.0);
        card(ui, tokens, "Página e navegador", |ui| {
            page_metrics(ui, state, page, tokens, narrow);
        });
        // Nothing to back up before signing in.
        if can_save_files && !state.on_login {
            ui.add_space(10.0);
            card(ui, tokens, "Backup do banco de dados", |ui| {
                backup(ui, session, state, tokens, narrow);
            });
        }
    });
}

/// The button that exports the database, and how the last export ended.
fn backup(
    ui: &mut egui::Ui,
    session: &mut Session,
    state: &mut HealthState,
    tokens: Tokens,
    narrow: bool,
) {
    if narrow {
        ui.set_width(ui.available_width());
    }
    ui.label(
        "Baixa um arquivo SQL com toda a estrutura do banco e todos os dados da família, para \
         restaurar num projeto novo do Supabase.",
    );
    ui.colored_label(
        tokens.text_muted,
        "O arquivo não é protegido por senha: guarde num lugar seguro. As senhas de login não \
         vão nele.",
    );
    ui.add_space(6.0);
    let enabled = session.check_enabled("backup.export");
    let button = ui.add_enabled(enabled.is_ok(), egui::Button::new("Exportar backup (SQL)"));
    if button.clicked() {
        state.backup = session
            .dispatch("backup.export", &Value::Null)
            .err()
            .map(|err| Err(session.explain(&err)));
    }
    match (&state.backup, enabled) {
        (Some(Ok(saved)), _) => {
            ui.colored_label(tokens.status_online, saved);
        }
        (Some(Err(err)), _) => {
            ui.colored_label(
                tokens.over_budget,
                format!("O backup não foi exportado: {err}"),
            );
        }
        (None, Err(reason)) => {
            ui.colored_label(tokens.text_muted, session.explain(&reason));
        }
        (None, Ok(_)) => {}
    }
}

/// Starts a round of checks when one is due, and wakes the app up for the next.
fn keep_checking(ctx: &egui::Context, session: &mut Session) {
    if session.check_enabled("health.check").is_err() {
        return;
    }
    if session.seconds_until_health_check() == 0 {
        let _ = session.dispatch("health.check", &Value::Null);
        ctx.request_repaint_after(Duration::from_millis(100));
    } else {
        ctx.request_repaint_after(Duration::from_secs(session.seconds_until_health_check()));
    }
}

fn card(ui: &mut egui::Ui, tokens: Tokens, title: &str, content: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::group(ui.style())
        .fill(tokens.bg_card)
        .corner_radius(tokens.radius_md)
        .inner_margin(egui::Margin::same(16))
        .show(ui, |ui| {
            ui.strong(title);
            ui.add_space(8.0);
            content(ui);
        });
}

fn servers(ui: &mut egui::Ui, session: &Session, tokens: Tokens) {
    egui::Grid::new("health_servers")
        .striped(true)
        .spacing([20.0, 8.0])
        .show(ui, |ui| {
            for title in [
                "Serviço",
                "Situação",
                "Resposta",
                "Média",
                "Mais lenta",
                "Disponibilidade",
                "Histórico",
            ] {
                ui.strong(title);
            }
            ui.end_row();
            for service in Service::ALL {
                ui.label(service_name(service));
                let health = session.service_health(service);
                if let Some(reason) = session.unchecked_reason(service) {
                    ui.colored_label(tokens.text_muted, reason);
                    ui.end_row();
                    continue;
                }
                let condition = health.condition();
                ui.colored_label(
                    condition_color(condition, tokens),
                    condition_name(condition),
                );
                let answer = health.last().filter(|check| check.failure.is_none());
                for millis in [
                    answer.map(|check| check.millis),
                    health.average_millis(),
                    health.slowest_millis(),
                ] {
                    ui.label(millis.map_or_else(|| "—".to_string(), format::millis));
                }
                ui.label(availability(health).unwrap_or_else(|| "—".to_string()));
                history(ui, session, health, tokens);
                ui.end_row();
            }
        });
}

/// [`servers`] on a phone: a block of lines per service.
fn server_list(ui: &mut egui::Ui, session: &Session, tokens: Tokens) {
    ui.set_width(ui.available_width());
    let millis = |value: Option<u64>| value.map_or_else(|| "—".to_string(), format::millis);
    for service in Service::ALL {
        ui.separator();
        ui.strong(service_name(service));
        if let Some(reason) = session.unchecked_reason(service) {
            ui.colored_label(tokens.text_muted, reason);
            continue;
        }
        let health = session.service_health(service);
        let condition = health.condition();
        ui.colored_label(
            condition_color(condition, tokens),
            condition_name(condition),
        );
        let answer = health.last().filter(|check| check.failure.is_none());
        ui.label(format!(
            "Resposta {} · média {} · mais lenta {}",
            millis(answer.map(|check| check.millis)),
            millis(health.average_millis()),
            millis(health.slowest_millis()),
        ));
        ui.label(format!(
            "Disponibilidade {}",
            availability(health).unwrap_or_else(|| "—".to_string())
        ));
        history(ui, session, health, tokens);
    }
}

/// Why each service that failed its last check did.
fn failures(ui: &mut egui::Ui, session: &Session, tokens: Tokens) {
    for service in Service::ALL {
        if session.unchecked_reason(service).is_none()
            && let Some(failure) = session
                .service_health(service)
                .last()
                .and_then(|check| check.failure.as_deref())
        {
            ui.add_space(4.0);
            ui.colored_label(
                tokens.over_budget,
                format!("{}: {failure}", service_name(service)),
            );
        }
    }
}

const fn condition_color(condition: Condition, tokens: Tokens) -> egui::Color32 {
    match condition {
        Condition::Unknown => tokens.text_muted,
        Condition::Good => tokens.status_online,
        Condition::Slow => tokens.status_offline,
        Condition::Failing => tokens.over_budget,
    }
}

/// One bar per check, the latest at the right: as tall as its answer took, against the slowest
/// one; a failure takes the whole height in the failure colour. Hovering tells each.
fn history(ui: &mut egui::Ui, session: &Session, health: &ServiceHealth, tokens: Tokens) {
    let mut width = f32::from(BARS) * BAR_STEP;
    if layout::is_narrow(ui.ctx(), tokens) {
        width = width.min(ui.available_width());
    }
    let size = egui::vec2(width, BAR_HEIGHT);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::hover());
    ui.painter().hline(
        rect.x_range(),
        rect.bottom(),
        egui::Stroke::new(1.0, tokens.text_muted),
    );
    let slowest = health.slowest_millis().unwrap_or(0).max(1);
    let pointer = response.hover_pos();
    let mut hovered = None;
    let mut right = rect.right();
    for check in health.checks().rev().take(usize::from(BARS)) {
        let (share, color) = if check.failure.is_some() {
            (1.0, tokens.over_budget)
        } else {
            (check.millis as f32 / slowest as f32, tokens.accent)
        };
        if right - BAR_STEP < rect.left() - 0.5 {
            break;
        }
        let slot = egui::Rect::from_min_max(
            egui::pos2(right - BAR_STEP, rect.top()),
            egui::pos2(right, rect.bottom()),
        );
        let bar = egui::Rect::from_min_max(
            egui::pos2(
                right - BAR_WIDTH,
                rect.bottom() - (BAR_HEIGHT * share).max(BAR_WIDTH),
            ),
            slot.right_bottom(),
        );
        ui.painter().rect_filled(bar, 1.0, color);
        if pointer.is_some_and(|at| slot.x_range().contains(at.x)) {
            hovered = Some(check);
        }
        right -= BAR_STEP;
    }
    if let Some(check) = hovered {
        response.on_hover_text(check_text(session, check));
    }
}

fn check_text(session: &Session, check: &Check) -> String {
    let outcome = check
        .failure
        .clone()
        .unwrap_or_else(|| format::millis(check.millis));
    match session.local_time(check.at) {
        Some(at) => format!("{} · {outcome}", at.to_br_string()),
        None => outcome,
    }
}

fn page_metrics(
    ui: &mut egui::Ui,
    state: &HealthState,
    page: Option<&PageHealth>,
    tokens: Tokens,
    narrow: bool,
) {
    if narrow {
        ui.set_width(ui.available_width());
    }
    let mut rows: Vec<(&str, String, &str)> = Vec::new();
    if let Some(page) = page {
        if let Some(online) = page.online {
            let text = if online { "Conectado" } else { "Sem internet" };
            rows.push(("Internet", text.to_string(), "o que o navegador informa"));
        }
        if let Some(millis) = page.ready_millis {
            rows.push((
                "Abertura do app",
                format::millis(millis),
                "de abrir a página até o app aparecer",
            ));
        }
        if let Some(millis) = page.first_byte_millis {
            rows.push((
                "Primeira resposta do site",
                format::millis(millis),
                "de abrir a página até o site começar a responder",
            ));
        }
        if let Some(download) = page.program {
            rows.push((
                "Download do programa",
                download_text(download),
                "a maior parte da abertura na primeira visita",
            ));
        }
        if let Some(bytes) = page.memory_bytes {
            rows.push((
                "Memória do app",
                format::bytes(bytes),
                "cresce com o uso; recarregar a página libera",
            ));
        }
    }
    if let Some((average, longest)) = state.frame_millis() {
        // The graphics card's own work is not in it, so it cannot promise a smooth screen.
        let hint = if average <= FRAME_BUDGET_MILLIS {
            "trabalho do app a cada quadro, sem a placa de vídeo; o ideal é até 16 ms"
        } else {
            "acima de 16 ms por quadro, a tela pode parecer lenta"
        };
        rows.push((
            "Desenho da tela",
            format!(
                "{} em média, {} no pior",
                format::fine_millis(average),
                format::fine_millis(longest)
            ),
            hint,
        ));
    }
    if let Some(page) = page {
        if let Some(at) = page.last_modified.as_deref().and_then(published_at) {
            rows.push(("Versão publicada em", at, "a que está aberta agora"));
        }
        if let Some(name) = page.user_agent.as_deref().and_then(browser_name) {
            rows.push(("Navegador", name, ""));
        }
        if let Some(graphics) = &page.graphics {
            rows.push(("Modo gráfico", graphics.clone(), ""));
        }
    }
    let grid = egui::Grid::new("health_page")
        .striped(true)
        .spacing([20.0, 8.0]);
    layout::grid(ui, grid, narrow, |ui| {
        for (name, value, hint) in rows {
            ui.label(name);
            ui.strong(value);
            if !(narrow && hint.is_empty()) {
                ui.colored_label(tokens.text_muted, hint);
            }
            layout::end_row(ui, narrow);
        }
    });
    if page.is_none() {
        ui.colored_label(
            tokens.text_muted,
            "As medidas de abertura, memória e navegador existem só na versão web.",
        );
    }
}
