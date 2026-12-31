//! The app is locked from the moment a change is sent to Supabase until the year read after it
//! is loaded, driven through a transport that answers only when told.

use std::sync::{Arc, Mutex};

use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use oeconomicae_engine::{
    FixedClock, HttpTransport, SequentialIds, SupabaseConfig, TokenStore, Value, json,
};
use oeconomicae_storage::{HttpRequest, HttpResponse, OnDone, StorageError};
use oeconomicae_time::CivilDate;
use oeconomicae_ui_egui::cycle::unpaid_cards_note;
use oeconomicae_ui_egui::health::FileSaver;
use oeconomicae_ui_egui::{AppLaunchConfig, OeconomicaeApp};

const URL: &str = "https://demo.supabase.test";
const HOUSEHOLD: &str = "00000000-0000-0000-0000-000000000009";
const YEAR: &str = "00000000-0000-0000-0000-000000002027";
const CYCLE: &str = "00000000-0000-0000-0000-000000000002";
const CHECKING: &str = "00000000-0000-0000-0000-000000000010";
const CARD: &str = "00000000-0000-0000-0000-000000000012";
const DEBIT: &str = "00000000-0000-0000-0000-000000000021";
const CREDIT: &str = "00000000-0000-0000-0000-000000000022";
const STATEMENT: &str = "00000000-0000-0000-0000-000000000072";
const USER: &str = "00000000-0000-0000-0000-0000000000a1";

/// Holds every request until `answer`.
#[derive(Default)]
struct Held {
    sent: Mutex<Vec<HttpRequest>>,
    waiting: Mutex<Vec<OnDone<HttpResponse>>>,
}

impl std::fmt::Debug for Held {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Held")
    }
}

impl HttpTransport for Held {
    fn fetch(&self, request: HttpRequest, on_done: OnDone<HttpResponse>) {
        self.sent.lock().unwrap().push(request);
        self.waiting.lock().unwrap().push(on_done);
    }
}

/// The sign-in saved on the device, so the app starts by resuming it.
#[derive(Debug)]
struct Saved;

impl TokenStore for Saved {
    fn load(&self) -> Result<Option<String>, StorageError> {
        Ok(Some(
            json!({"url": URL, "refresh_token": "ref"}).to_string(),
        ))
    }

    fn save(&self, _value: &str) -> Result<(), StorageError> {
        Ok(())
    }

    fn clear(&self) -> Result<(), StorageError> {
        Ok(())
    }
}

/// Keeps the files the app saves.
#[derive(Debug, Default)]
struct Files(Mutex<Vec<(String, String)>>);

impl FileSaver for Files {
    fn save(&self, name: &str, _mime: &str, contents: &[u8]) -> Result<String, String> {
        let mut files = self.0.lock().unwrap();
        // A PDF's bytes are not all text; what the tests look for in it is.
        let contents = String::from_utf8_lossy(contents).into_owned();
        files.push((name.to_string(), contents));
        Ok(name.to_string())
    }
}

/// Operating year 2027 in one cycle, with a Débito section and a card whose statement has the
/// purchase "Mercado", checked or not.
pub fn year(checked: bool) -> String {
    json!([{
        "id": YEAR, "household_id": HOUSEHOLD, "label": 2027, "state": "operating",
        "cycles": [{"id": CYCLE, "start_date": "2026-12-24", "end_date": "2027-01-27"}],
        "money_accounts": [
            {"id": CHECKING, "name": "Conta", "kind": "checking", "closing_day": null,
             "due_day": null, "paid_from_account_id": null, "opening_balance": "1500.00"},
            {"id": CARD, "name": "Visa", "kind": "card", "closing_day": 20, "due_day": 28,
             "paid_from_account_id": CHECKING, "opening_balance": "0.00"},
        ],
        "sections": [
            {"id": DEBIT, "name": "Débito", "position": 0, "display": "subsheet",
             "direction": "out", "means_account_id": CHECKING, "settlement": "immediate",
             "budget": "500.00", "installments_allowed": false},
            {"id": CREDIT, "name": "Crédito", "position": 1, "display": "subsheet",
             "direction": "out", "means_account_id": CARD, "settlement": "on_statement_payment",
             "budget": "900.00", "installments_allowed": true},
        ],
        "recurring_templates": [], "budgets": [], "installment_plans": [],
        "statements": [
            {"id": STATEMENT, "cycle_id": CYCLE, "card_account_id": CARD,
             "closing_date": "2027-01-20", "due_date": "2027-01-27", "paid_amount": null,
             "paid_at": null},
        ],
        "entries": [
            {"id": "00000000-0000-0000-0000-000000000060", "cycle_id": CYCLE,
             "section_id": CREDIT, "date": "2027-01-08", "description": "Mercado", "flow": "out",
             "planned": "120.00", "settled_amount": null, "settled_at": null,
             "statement_id": STATEMENT, "installment_plan_id": null, "installment_number": null,
             "installment_count": null, "checked": checked},
        ],
        "transfers": [], "adjustments": [],
    }])
    .to_string()
}

fn years() -> String {
    json!([{"id": YEAR, "household_id": HOUSEHOLD, "label": 2027, "state": "operating",
            "cycles": [{"start_date": "2026-12-24", "end_date": "2027-01-27"}]}])
    .to_string()
}

pub struct App {
    harness: Harness<'static, OeconomicaeApp>,
    server: Arc<Held>,
    files: Arc<Files>,
}

impl App {
    /// Started with a saved sign-in whose answer has not come yet.
    fn starting() -> Self {
        Self::starting_sized(1100.0)
    }

    fn starting_sized(width: f32) -> Self {
        let server = Arc::new(Held::default());
        let mut launch = AppLaunchConfig::new(
            Arc::new(FixedClock(CivilDate::new(2027, 1, 10).unwrap())),
            Arc::new(SequentialIds::default()),
            server.clone(),
        );
        launch.supabase_config = Ok(Some(SupabaseConfig {
            url: URL.to_string(),
            anon_key: "sb_publishable_test".to_string(),
        }));
        launch.token_store = Some(Arc::new(Saved));
        let files = Arc::new(Files::default());
        launch.file_saver = Some(files.clone());
        let harness = Harness::builder()
            .with_size(egui::vec2(width, 700.0))
            .build_ui_state(
                |ui, app: &mut OeconomicaeApp| app.show(ui),
                OeconomicaeApp::new(launch),
            );
        let mut app = Self {
            harness,
            server,
            files,
        };
        app.settle();
        app
    }

    /// Signed in with the year loaded, on `screen`.
    fn on(screen: &str) -> Self {
        Self::on_year(screen, &year(false))
    }

    /// As `on`, with `year` loaded.
    pub fn on_year(screen: &str, year: &str) -> Self {
        let mut app = Self::signed_in(1100.0, year);
        app.click(Role::Button, Some(screen));
        app.server.sent.lock().unwrap().clear();
        app
    }

    /// Signed in with `year` loaded, in a window `width` wide.
    fn signed_in(width: f32, year: &str) -> Self {
        let mut app = Self::starting_sized(width);
        app.answer(
            200,
            &json!({"access_token": "tok", "refresh_token": "ref", "expires_in": 3600,
                    "user": {"id": USER, "email": "ana@example.test"}})
            .to_string(),
        );
        app.answer(
            200,
            &json!([{"id": HOUSEHOLD, "name": "Casa", "household_invites": [],
                     "household_members": [{"user_id": USER, "role": "owner",
                        "email": "ana@example.test", "created_at": "2026-12-01T10:00:00+00:00"}]}])
            .to_string(),
        );
        app.answer(200, &years());
        app.answer(200, year);
        assert_eq!(app.waiting(), None);
        app
    }

    /// Draws a few frames (the spinner repaints without end, so `run` would never settle).
    fn settle(&mut self) {
        self.harness.run_steps(4);
    }

    /// Answers the one request on its way.
    fn answer(&mut self, status: u16, body: &str) {
        let mut waiting = std::mem::take(&mut *self.server.waiting.lock().unwrap());
        assert_eq!(waiting.len(), 1);
        waiting.remove(0)(Ok(HttpResponse {
            status,
            body: body.as_bytes().to_vec(),
        }));
        self.settle();
    }

    /// Answers the year list and the year.
    fn reload(&mut self, checked: bool) {
        self.answer(200, &years());
        self.answer(200, &year(checked));
    }

    /// Clicks with the pointer the first widget with `role` (and `label`).
    pub fn click(&mut self, role: Role, label: Option<&str>) {
        self.harness
            .query_all_by_role(role)
            .find(|node| label.is_none() || node.accesskit_node().label().as_deref() == label)
            .unwrap()
            .click();
        self.settle();
    }

    fn sent(&self) -> usize {
        self.server.sent.lock().unwrap().len()
    }

    /// The addresses of the requests sent since the screen opened.
    pub fn sent_urls(&self) -> Vec<String> {
        let sent = self.server.sent.lock().unwrap();
        sent.iter().map(|request| request.url.clone()).collect()
    }

    /// Whether the button `label` is there and, if so, enabled.
    pub fn button(&self, label: &str) -> Option<bool> {
        self.harness
            .query_all_by_label(label)
            .find(|node| node.accesskit_node().role() == Role::Button)
            .map(|node| !node.accesskit_node().is_disabled())
    }

    /// What the lock says, when the app is locked.
    fn waiting(&self) -> Option<&'static str> {
        [
            "Conectando...",
            "Salvando...",
            "Carregando...",
            "Exportando...",
        ]
        .into_iter()
        .find(|label| {
            self.harness
                .query_all_by_label(label)
                .any(|node| node.accesskit_node().role() == Role::Label)
        })
    }

    pub fn shows(&self, text: &str) -> bool {
        self.harness.query_all_by_label_contains(text).count() > 0
    }

    fn type_into(&mut self, field: usize, text: &str) {
        self.harness
            .query_all_by_role(Role::TextInput)
            .nth(field)
            .unwrap()
            .click();
        self.settle();
        self.harness.event(egui::Event::Text(text.to_string()));
        self.settle();
    }

    fn field(&self, field: usize) -> String {
        self.harness
            .query_all_by_role(Role::TextInput)
            .nth(field)
            .unwrap()
            .accesskit_node()
            .value()
            .unwrap_or_default()
    }
}

#[test]
fn checking_a_card_item_locks_the_app_until_the_year_is_back() {
    let mut app = App::on("Cartão");
    app.click(Role::CheckBox, None);
    assert_eq!(app.waiting(), Some("Salvando..."));
    assert_eq!(app.sent(), 1);

    // Neither the checkbox nor the sidebar answers, to the pointer, keyboard or screen reader.
    app.click(Role::CheckBox, None);
    app.harness.key_press(egui::Key::Space);
    app.harness.key_press(egui::Key::Escape);
    app.settle();
    app.harness
        .query_all_by_label("Contas")
        .find(|node| node.accesskit_node().role() == Role::Button)
        .unwrap()
        .click_accesskit();
    app.settle();
    app.click(Role::Button, Some("Contas"));
    assert_eq!(app.sent(), 1);
    assert!(app.shows("Mercado"));
    assert_eq!(app.waiting(), Some("Salvando..."));

    // Saved is not enough: what is shown is still the year from before.
    app.answer(200, r#"[{"id":"x"}]"#);
    assert_eq!(app.waiting(), Some("Carregando..."));
    app.click(Role::Button, Some("Contas"));
    assert!(app.shows("Mercado"));

    app.reload(true);
    assert_eq!(app.waiting(), None);
    app.click(Role::Button, Some("Contas"));
    assert!(!app.shows("Mercado"));
}

#[test]
fn launching_locks_the_app_and_then_gives_the_cursor_back_to_the_date() {
    let mut app = App::on("Lançar");
    app.type_into(1, "Padaria");
    app.type_into(2, "12,50");
    // The sidebar has a Lançar too; the form's is the last.
    let launch = |app: &mut App| {
        app.harness
            .query_all_by_label("Lançar")
            .rfind(|node| node.accesskit_node().role() == Role::Button)
            .unwrap()
            .click();
        app.settle();
    };
    launch(&mut app);
    assert_eq!(app.waiting(), Some("Salvando..."));
    assert_eq!(app.sent(), 1);
    launch(&mut app);
    assert_eq!(app.sent(), 1);

    app.answer(201, r#"[{"id":"x"}]"#);
    app.harness.event(egui::Event::Text("9".to_string()));
    app.settle();
    assert_eq!(app.field(0), "10/01/2027");

    app.reload(false);
    assert_eq!(app.waiting(), None);
    // The date has the cursor with its text selected: typing replaces it.
    app.harness.event(egui::Event::Text("11012027".to_string()));
    app.settle();
    assert_eq!(app.field(0), "11/01/2027");
}

#[test]
fn a_failed_change_unlocks_the_app_and_says_why() {
    let mut app = App::on("Cartão");
    app.click(Role::CheckBox, None);
    app.answer(500, "");
    assert_eq!(app.waiting(), Some("Carregando..."));
    // Even when the year cannot be read again.
    app.answer(500, "");
    assert_eq!(app.waiting(), None);
    assert!(app.shows("Não foi possível"));
    app.click(Role::CheckBox, None);
    assert_eq!(app.waiting(), Some("Salvando..."));
}

#[test]
fn a_preference_and_the_saved_sign_in_lock_the_app_too() {
    let app = App::starting();
    assert_eq!(app.waiting(), Some("Conectando..."));

    let mut app = App::on("Preferências");
    app.click(Role::RadioButton, Some("Escuro"));
    assert_eq!(app.waiting(), Some("Salvando..."));
    app.answer(200, "{}");
    assert_eq!(app.waiting(), None);
}

#[test]
fn a_cycle_offers_its_closing_once_the_card_is_paid() {
    let mut app = App::on("Ciclo");
    let offered = |app: &App| {
        app.harness
            .query_all_by_label("Fechar ciclo")
            .any(|node| node.accesskit_node().role() == Role::Button)
    };
    assert!(!offered(&app));
    assert!(app.shows(&unpaid_cards_note(&["Visa"])));

    // Paid in Cartão: the year comes back with Mercado settled.
    app.click(Role::Button, Some("Cartão"));
    app.click(Role::Button, Some("Pagar fatura (R$ 120,00)"));
    app.answer(200, "120.00");
    let mut paid: Value = year(true).parse().unwrap();
    paid[0]["statements"][0]["paid_amount"] = json!("120.00");
    paid[0]["statements"][0]["paid_at"] = json!("2027-01-27");
    paid[0]["entries"][0]["settled_amount"] = json!("120.00");
    paid[0]["entries"][0]["settled_at"] = json!("2027-01-27");
    app.answer(200, &years());
    app.answer(200, &paid.to_string());
    app.click(Role::Button, Some("Ciclo"));
    assert!(offered(&app));
    assert!(!app.shows("Para fechar este ciclo"));
}

/// Configurações of a year being set up, with every form open.
#[test]
fn the_setup_of_a_year_fits_a_phone_with_every_form_open() {
    let setup = json!({
        "state": "configuring", "statements": [], "entries": [],
        "recurring_templates": [{"id": "00000000-0000-0000-0000-000000000051",
            "section_id": DEBIT, "description": "Feira da semana", "flow": "out",
            "estimated": "80.00", "position": 0}],
    });
    let mut loaded: Value = year(false).parse().unwrap();
    for (key, value) in setup.as_object().unwrap() {
        loaded[0][key] = value.clone();
    }
    // The narrower one is a phone with a large font.
    for width in [360.0, 200.0] {
        let mut app = App::signed_in(width, &loaded.to_string());
        let mut open = |button: &str| {
            app.harness
                .get_by_role_and_label(Role::Button, button)
                .click_accesskit();
            app.settle();
            crate::narrow::assert_nothing_past_the_edge(&app.harness);
        };
        for button in [
            "Mais",
            "Configurações",
            "Família “Casa”",
            "Novo exercício",
            "Editar ciclos",
            "Nova conta",
            "Nova seção",
            "Novo lançamento recorrente",
        ] {
            open(button);
        }
        for text in ["1. Crédito", "Feira da semana", "Salvar seção"] {
            assert!(app.harness.query_by_label(text).is_some(), "{text}");
        }
    }
}

/// Answers each table of a backup with one user and nothing else, until it ends or `rounds`
/// answers were given.
fn answer_backup(app: &mut App, rounds: usize) {
    for _ in 0..rounds {
        if app.waiting().is_none() {
            return;
        }
        let url = app.sent_urls().last().unwrap().clone();
        let member = url.contains("/household_members?") && !url.contains("gt.");
        let body = json!([{"user_id": USER, "email": "ana@example.test"}]).to_string();
        app.answer(200, if member { &body } else { "[]" });
    }
}

#[test]
fn the_backup_is_exported_from_saude_and_saved_as_a_file() {
    for width in [1100.0, 360.0] {
        let mut app = App::signed_in(width, &year(false));
        if width < 600.0 {
            app.click(Role::Button, Some("Mais"));
        }
        app.click(Role::Button, Some("Saúde"));
        // The screen's own checks of Auth and the database.
        for on_done in std::mem::take(&mut *app.server.waiting.lock().unwrap()) {
            on_done(Ok(HttpResponse {
                status: 200,
                body: b"[]".to_vec(),
            }));
        }
        app.settle();
        if width < 600.0 {
            crate::narrow::assert_nothing_past_the_edge(&app.harness);
        }
        app.harness
            .query_all_by_label("Exportar backup (SQL)")
            .next()
            .unwrap()
            .scroll_to_me();
        app.settle();

        app.click(Role::Button, Some("Exportar backup (SQL)"));
        assert_eq!(app.waiting(), Some("Exportando..."));
        app.answer(503, r#"{"message":"fora do ar"}"#);
        assert_eq!(app.waiting(), None);
        assert!(app.shows("O backup não foi exportado: fora do ar"));
        assert!(app.files.0.lock().unwrap().is_empty());

        app.click(Role::Button, Some("Exportar backup (SQL)"));
        assert!(!app.shows("fora do ar"));
        answer_backup(&mut app, 40);
        assert!(app.shows("Backup exportado: oeconomicae-backup-"));
        let files = app.files.0.lock().unwrap();
        assert_eq!(files.len(), 1);
        assert!(files[0].1.contains("create table public.households"));
    }
}

/// Year 2027 in three cycles.
fn year_of_three_cycles() -> String {
    let mut year: Value = year(false).parse().unwrap();
    let cycles = year[0]["cycles"].as_array_mut().unwrap();
    for (id, start, end) in [
        (3, "2027-01-28", "2027-02-27"),
        (4, "2027-02-28", "2027-03-27"),
    ] {
        cycles.push(json!({
            "id": format!("00000000-0000-0000-0000-00000000000{id}"),
            "start_date": start, "end_date": end,
        }));
    }
    year.to_string()
}

/// The ticks of the open dialog of Imprimir.
fn ticks(app: &App) -> Vec<bool> {
    app.harness
        .query_all_by_role(Role::CheckBox)
        .filter(|node| {
            let label = node.accesskit_node().label().unwrap_or_default();
            label.starts_with("Ciclo ")
        })
        .map(|node| node.accesskit_node().toggled() == Some(egui::accesskit::Toggled::True))
        .collect()
}

/// The dialog's Imprimir, the last button with that name.
fn confirm_print(app: &mut App) {
    app.harness
        .query_all_by_role_and_label(Role::Button, "Imprimir")
        .last()
        .unwrap()
        .click();
    app.settle();
}

#[test]
fn imprimir_exports_only_the_ticked_cycles_as_a_pdf() {
    for width in [1100.0, 360.0] {
        let mut app = App::signed_in(width, &year_of_three_cycles());
        app.click(Role::Button, Some("Ciclo"));
        app.click(Role::Button, Some("Imprimir"));
        assert_eq!(ticks(&app), [true; 3]);
        if width < 600.0 {
            crate::narrow::assert_nothing_past_the_edge(&app.harness);
        }

        // Cancelar only closes it, and it opens with every cycle ticked again.
        app.click(Role::CheckBox, Some("Ciclo 2 · 28/Jan a 27/Fev"));
        assert_eq!(ticks(&app), [true, false, true]);
        app.click(Role::Button, Some("Cancelar"));
        assert!(ticks(&app).is_empty());
        assert!(app.files.0.lock().unwrap().is_empty());
        app.click(Role::Button, Some("Imprimir"));
        assert_eq!(ticks(&app), [true; 3]);

        app.click(Role::CheckBox, Some("Ciclo 2 · 28/Jan a 27/Fev"));
        confirm_print(&mut app);
        assert!(ticks(&app).is_empty());
        assert!(app.shows("PDF exportado: oeconomicae-2027-ciclos.pdf"));
        let files = app.files.0.lock().unwrap();
        assert_eq!(files.len(), 1);
        let pdf = &files[0].1;
        assert!(pdf.starts_with("%PDF-"));
        assert!(pdf.contains("(Mercado)"));
        // A text with accents or a middle dot is written in hexadecimal.
        let has = |text: &str| {
            let hex: String = text.bytes().map(|b| format!("{b:02X}")).collect();
            pdf.contains(&hex)
        };
        // The cover and one page per cycle.
        assert!(has("de 3") && has("28/Fev") && !has("28/Jan"));
        assert!(pdf.contains("(Casa)") && pdf.contains("(Ciclos 1 e 3)"));
        assert!(pdf.contains("(ana@example.test (dono))"));
        assert!(pdf.contains("(Impresso em 10/01/2027 00:00)"));
    }
}

#[test]
fn imprimir_needs_a_ticked_cycle() {
    let mut app = App::on("Ciclo");
    app.click(Role::Button, Some("Imprimir"));
    app.click(Role::CheckBox, Some("Ciclo 1 · 24/Dez a 27/Jan"));
    confirm_print(&mut app);
    assert_eq!(ticks(&app), [false]);
    assert!(app.files.0.lock().unwrap().is_empty());
}

#[test]
fn imprimir_is_in_sight_when_the_top_does_not_fit_in_one_line() {
    let app = App::signed_in(640.0, &year(false));
    let button = app
        .harness
        .get_by_role_and_label(Role::Button, "Imprimir")
        .rect();
    assert!(button.right() <= app.harness.ctx.content_rect().right());
    // Whole, on the next line: not squeezed at the end of the first.
    let recurring = app
        .harness
        .get_by_role_and_label(Role::Button, "Gerar lançamentos recorrentes")
        .rect();
    assert!((button.height() - recurring.height()).abs() < 0.5);
}

#[test]
fn one_cycle_is_printed_by_unticking_all_and_ticking_it() {
    let mut app = App::on_year("Ciclo", &year_of_three_cycles());
    app.click(Role::Button, Some("Imprimir"));
    app.click(Role::Button, Some("Desmarcar todos"));
    assert_eq!(ticks(&app), [false; 3]);
    app.click(Role::Button, Some("Marcar todos"));
    assert_eq!(ticks(&app), [true; 3]);

    app.click(Role::Button, Some("Desmarcar todos"));
    app.click(Role::CheckBox, Some("Ciclo 2 · 28/Jan a 27/Fev"));
    assert_eq!(ticks(&app), [false, true, false]);
    // Not all are ticked, so the button ticks them.
    assert_eq!(app.button("Marcar todos"), Some(true));
    confirm_print(&mut app);
    assert!(app.shows("PDF exportado: oeconomicae-2027-ciclo-2.pdf"));
}

#[test]
fn the_subsheets_are_printed_unless_unticked() {
    const SUBSHEETS: &str = "Imprimir as sub-planilhas de cada ciclo";
    for width in [1100.0, 360.0] {
        let mut app = App::signed_in(width, &year(false));
        app.click(Role::Button, Some("Ciclo"));
        app.click(Role::Button, Some("Imprimir"));
        if width < 600.0 {
            crate::narrow::assert_nothing_past_the_edge(&app.harness);
        }
        confirm_print(&mut app);
        app.click(Role::Button, Some("Imprimir"));
        app.click(Role::CheckBox, Some(SUBSHEETS));
        confirm_print(&mut app);

        let files = app.files.0.lock().unwrap();
        let has = |index: usize, text: &str| files[index].1.contains(text);
        assert_eq!(files.len(), 2);
        assert!(has(0, "(Mercado)"));
        assert!(!has(1, "(Mercado)"));
        // The cycle's own table is there all the same.
        assert!(has(1, "(Saldo do ciclo)"));
    }
}
