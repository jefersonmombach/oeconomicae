//! The phone's layout: bottom navigation and the cycle as a list below 600 dp, and the wide
//! layout untouched from there on.

use std::sync::Arc;

use egui::accesskit::{Role, Toggled};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use oeconomicae_engine::{FixedClock, SequentialIds, Session};
use oeconomicae_money::{CurrencyCode, Money};
use oeconomicae_time::CivilDate;
use oeconomicae_ui_egui::cycle::{self, CycleState, Row, RowKind};
use oeconomicae_ui_egui::cycle_list::lines;
use oeconomicae_ui_egui::theme::Tokens;
use oeconomicae_ui_egui::{AppLaunchConfig, OeconomicaeApp};

/// The demo household in January, when the first cycle has an executed and a planned item.
fn clock() -> Arc<FixedClock> {
    Arc::new(FixedClock(CivilDate::new(2027, 1, 10).unwrap()))
}

fn app(width: f32) -> Harness<'static, OeconomicaeApp> {
    let mut launch = AppLaunchConfig::new(
        clock(),
        Arc::new(SequentialIds::default()),
        oeconomicae_storage::platform_transport(),
    );
    launch.demo = true;
    let mut harness = Harness::builder().with_size((width, 740.0)).build_ui_state(
        |ui, app: &mut OeconomicaeApp| app.show(ui),
        OeconomicaeApp::new(launch),
    );
    harness.run();
    harness
}

fn has_button<S>(harness: &Harness<'_, S>, label: &str) -> bool {
    harness
        .query_all_by_role_and_label(Role::Button, label)
        .next()
        .is_some()
}

/// The empty border the harness draws, and the margin of the app's panels inside it.
const HARNESS_MARGIN: f32 = 8.0;
const PANEL_MARGIN: f32 = 8.0;

/// Nothing in the app needs scrolling sideways: every node ends within its panel.
pub fn assert_nothing_past_the_edge(harness: &Harness<'_, OeconomicaeApp>) {
    assert_within(harness, HARNESS_MARGIN + PANEL_MARGIN);
}

/// The same for a screen drawn without the app's panels.
pub fn assert_screen_fits<S>(harness: &Harness<'_, S>) {
    assert_within(harness, HARNESS_MARGIN);
}

fn assert_within<S>(harness: &Harness<'_, S>, margin: f32) {
    let edge = harness.ctx.content_rect().right() - margin + 0.5;
    for node in harness.query_all_by(|_| true) {
        let node = node.accesskit_node();
        if let Some(bounds) = node.raw_bounds() {
            let (right, name) = (bounds.x1 as f32, node.label().or(node.value()));
            assert!(right <= edge, "{:?} {name:?} ends at {right}", node.role());
        }
    }
}

/// Through accesskit: a pointer click lands where the node would be without the UI's zoom.
fn tap<S>(harness: &mut Harness<'_, S>, label: &str) {
    harness
        .get_by_role_and_label(Role::Button, label)
        .click_accesskit();
    harness.run();
}

#[test]
fn the_bottom_navigation_replaces_the_sidebar_only_below_600_dp() {
    let phone = app(599.0);
    for tab in ["Ciclo", "Lançar", "Cartão", "Mais"] {
        assert!(has_button(&phone, tab), "{tab}");
    }
    assert!(!has_button(&phone, "Relatórios"));
    assert!(phone.query_by_label("Entrada prevista").is_none());

    let wide = app(600.0);
    assert!(!has_button(&wide, "Mais"));
    assert!(has_button(&wide, "Relatórios"));
    assert!(wide.query_by_label("Entrada prevista").is_some());
}

#[test]
fn a_larger_font_keeps_a_wide_windows_layout_and_a_phones_tabs_on_screen() {
    let mut wide = app(1000.0);
    tap(&mut wide, "Preferências");
    wide.get_by_role_and_label(Role::RadioButton, "Grande")
        .click_accesskit();
    wide.run();
    assert!(!has_button(&wide, "Mais"));

    let mut phone = app(360.0);
    tap(&mut phone, "Mais");
    tap(&mut phone, "Preferências");
    phone
        .get_by_role_and_label(Role::RadioButton, "Muito grande")
        .click_accesskit();
    phone.run();
    let window = phone.ctx.content_rect();
    for tab in ["Ciclo", "Lançar", "Cartão", "Mais"] {
        // In points, three pixels each at this zoom.
        let node = phone.get_by_role_and_label(Role::Button, tab);
        let bounds = node.accesskit_node().raw_bounds().unwrap();
        let right = bounds.x1 as f32;
        assert!(right <= window.right(), "{tab} ends at {right}: {window}");
        assert!((bounds.y1 - bounds.y0) * 3.0 >= 47.9, "{tab}: {bounds:?}");
    }
}

#[test]
fn every_screen_is_reached_on_a_phone() {
    let mut harness = app(360.0);
    for screen in [
        "Contas",
        "Orçamentos",
        "Relatórios",
        "Configurações",
        "Preferências",
        "Saúde",
    ] {
        tap(&mut harness, "Mais");
        tap(&mut harness, screen);
        // The list is gone: only the screen's own title says its name.
        assert!(!has_button(&harness, screen), "{screen}");
        assert!(harness.query_by_label(screen).is_some(), "{screen}");
        // Lançar is one tap from anywhere.
        tap(&mut harness, "Lançar");
        assert!(harness.query_by_label("Valor (R$)").is_some());
    }
    // The account is under Mais too.
    tap(&mut harness, "Mais");
    assert!(harness.query_by_label("Modo Local").is_some());
    tap(&mut harness, "Entrar");
    assert!(harness.query_by_label("Senha").is_some());
}

#[test]
fn the_login_form_fits_a_phone() {
    let mut harness = app(360.0);
    tap(&mut harness, "Mais");
    tap(&mut harness, "Entrar");
    let window = harness.ctx.content_rect();
    for field in
        harness.query_all_by(|node| matches!(node.role(), Role::TextInput | Role::PasswordInput))
    {
        let bounds = field.accesskit_node().raw_bounds().unwrap();
        assert!(bounds.x0 as f32 >= window.left() && bounds.x1 as f32 <= window.right());
    }
}

#[test]
fn with_a_large_font_the_amounts_of_the_cycle_stay_on_a_phones_screen() {
    let mut harness = app(360.0);
    tap(&mut harness, "Mais");
    tap(&mut harness, "Preferências");
    harness
        .get_by_role_and_label(Role::RadioButton, "Grande")
        .click_accesskit();
    harness.run();
    tap(&mut harness, "Ciclo");
    let window = harness.ctx.content_rect();
    let right = |label: &str| {
        let node = harness.get_by_label(label);
        node.accesskit_node().raw_bounds().unwrap().x1 as f32
    };
    for label in ["Gerar lançamentos recorrentes", "-400,00"] {
        assert!(right(label) <= window.right(), "{label}: {}", right(label));
    }
}

#[test]
fn accounts_and_reports_fit_a_phone_and_keep_every_number() {
    let mut harness = app(360.0);
    tap(&mut harness, "Mais");
    tap(&mut harness, "Contas");
    assert_nothing_past_the_edge(&harness);
    for text in [
        "saldo inicial 1.500,00",
        "fatura fecha dia 20 e vence dia 28; paga pela Conta Corrente",
        "24/12/2026 · Principal\nsaldo 6.500,00",
    ] {
        assert!(harness.query_by_label(text).is_some(), "{text}");
    }
    tap(&mut harness, "Mais");
    tap(&mut harness, "Relatórios");
    assert_nothing_past_the_edge(&harness);
    for text in ["Total de saídas", "previsto 634,50", "Saldo inicial"] {
        assert!(harness.query_by_label(text).is_some(), "{text}");
    }
}

#[test]
fn every_screen_and_form_fits_a_phone_whatever_the_font() {
    for size in ["Normal", "Média", "Grande"] {
        let mut harness = app(360.0);
        tap(&mut harness, "Mais");
        tap(&mut harness, "Preferências");
        harness
            .get_by_role_and_label(Role::RadioButton, size)
            .click_accesskit();
        harness.run();
        assert_nothing_past_the_edge(&harness);
        for screen in [
            "Contas",
            "Orçamentos",
            "Relatórios",
            "Configurações",
            "Saúde",
        ] {
            tap(&mut harness, "Mais");
            tap(&mut harness, screen);
            assert_nothing_past_the_edge(&harness);
        }
        for (screen, forms) in [
            ("Lançar", &[][..]),
            (
                "Cartão",
                &["Nova compra", "Cancelar", "Nova compra parcelada"],
            ),
            ("Ciclo", &["Novo item no Principal", "Nova transferência"]),
        ] {
            tap(&mut harness, screen);
            assert_nothing_past_the_edge(&harness);
            for form in forms {
                tap(&mut harness, form);
                assert_nothing_past_the_edge(&harness);
            }
        }
    }
}

#[test]
fn budgets_and_launches_on_a_phone_keep_every_number() {
    let mut harness = app(360.0);
    tap(&mut harness, "Mais");
    tap(&mut harness, "Orçamentos");
    let spent = "orçamento 800,00 · gasto 234,50";
    assert!(harness.query_all_by_label(spent).next().is_some());
    assert!(harness.query_all_by_label("565,50").next().is_some());
    tap(&mut harness, "Lançar");
    assert!(harness.query_by_label("24/12/2026 · efetivado").is_some());
}

/// The Ciclo screen of the first cycle on a phone, tall enough to draw every row.
fn cycle_on_a_phone() -> Harness<'static, CycleState> {
    let mut session = Session::new(clock(), Arc::new(SequentialIds::default()), None);
    session.load_demo().unwrap();
    let mut harness = Harness::builder()
        .with_size((360.0, 2400.0))
        .build_ui_state(
            move |ui, state: &mut CycleState| {
                cycle::show(ui, &mut session, state, None, Tokens::light());
            },
            CycleState::default(),
        );
    harness.run();
    harness
}

#[test]
fn the_cycle_list_shows_state_and_amount_and_opens_the_details_on_tap() {
    let mut harness = cycle_on_a_phone();
    let checked = |label: &str| {
        harness
            .get_by_role_and_label(Role::CheckBox, label)
            .accesskit_node()
            .toggled()
    };
    assert_eq!(checked("Executado: Salário"), Some(Toggled::True));
    assert_eq!(checked("Executado: Luz"), Some(Toggled::False));
    assert!(harness.query_by_label("-400,00").is_some());
    assert!(harness.query_by_label("executado").is_some());
    assert!(!has_button(&harness, "Editar"));

    tap(&mut harness, "Luz");
    assert!(harness.query_by_label("Previsto: R$ -400,00").is_some());
    // Another row's details take the place of these.
    tap(&mut harness, "Salário");
    assert!(harness.query_by_label("Previsto: R$ -400,00").is_none());
    assert!(harness.query_by_label("Realizado: R$ 5.000,00").is_some());

    tap(&mut harness, "Editar");
    let draft = harness.state().entry.clone().unwrap();
    assert_eq!(draft.description, "Salário");
    tap(&mut harness, "Cancelar");
    tap(&mut harness, "Salário");
    assert!(!has_button(&harness, "Editar"));
}

#[test]
fn ticking_a_row_of_the_list_asks_to_execute_it() {
    let mut harness = cycle_on_a_phone();
    harness
        .get_by_role_and_label(Role::CheckBox, "Executado: Luz")
        .click();
    harness.run();
    // The demo has no Supabase: the command went out and was refused.
    assert!(harness.state().error.is_some());
}

#[test]
fn a_table_row_folds_into_signed_lines() {
    let brl = |minor| Some(Money::new(minor, CurrencyCode::BRL));
    let row = |kind| Row {
        kind,
        label: "x".to_string(),
        planned_in: None,
        planned_out: None,
        actual_in: None,
        actual_out: None,
    };
    let mut total = row(RowKind::Total);
    (total.planned_in, total.actual_in) = (brl(600), brl(600));
    (total.planned_out, total.actual_out) = (brl(300), brl(50));
    let folded: Vec<_> = lines(&total)
        .into_iter()
        .map(|l| (l.label.clone(), l.amount(), l.state))
        .collect();
    assert_eq!(
        folded,
        [
            (
                "Total de entradas".to_string(),
                brl(600),
                "realizado".to_string()
            ),
            (
                "Total de saídas".to_string(),
                brl(-50),
                "realizado · previsto -3,00".to_string()
            ),
        ]
    );
    // Nothing paid yet: the planned amount is the one that matters.
    let mut reserve = row(RowKind::Reserve);
    reserve.planned_out = brl(300);
    let line = lines(&reserve).remove(0);
    assert_eq!(
        (line.amount(), line.state.as_str()),
        (brl(-300), "previsto")
    );
}
