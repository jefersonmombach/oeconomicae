//! The whole app drawn offscreen with the demo household, read through its accessibility tree.

use std::sync::Arc;

use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use oeconomicae_engine::{FixedClock, SequentialIds};
use oeconomicae_time::CivilDate;
use oeconomicae_ui_egui::{AppLaunchConfig, OeconomicaeApp};

fn demo_app() -> Harness<'static, OeconomicaeApp> {
    let mut launch = AppLaunchConfig::new(
        Arc::new(FixedClock(CivilDate::new(2027, 3, 10).unwrap())),
        Arc::new(SequentialIds::default()),
        oeconomicae_storage::platform_transport(),
    );
    launch.demo = true;
    let mut harness = Harness::new_ui_state(
        |ui, app: &mut OeconomicaeApp| app.show(ui),
        OeconomicaeApp::new(launch),
    );
    harness.run();
    harness
}

#[test]
fn the_top_bar_names_todays_cycle_as_the_spreadsheet_does() {
    let harness = demo_app();
    assert!(
        harness
            .query_by_label("Exercício 2027 · Ciclo 3 · 24/Fev a 23/Mar")
            .is_some()
    );
}

#[test]
fn the_cycle_screen_shows_amounts_with_thousand_dots() {
    let harness = demo_app();
    assert!(
        harness
            .query_by_label_contains("orçamento R$ 1.200,00")
            .is_some()
    );
}

#[test]
fn the_reports_screen_opens_on_todays_cycle() {
    let mut harness = demo_app();
    harness
        .query_all_by_label("Relatórios")
        .next()
        .unwrap()
        .click();
    harness.run();
    assert!(
        harness
            .query_by_label("Ciclo 3 · 24/Fev a 23/Mar")
            .is_some()
    );
    assert!(harness.query_by_label("Total de saídas").is_some());
    assert!(harness.query_by_label("634,50").is_some());
    assert!(harness.query_by_label("Saldos por conta").is_some());
}

fn open(harness: &mut Harness<'static, OeconomicaeApp>, screen: &str) {
    harness
        .query_all_by_label(screen)
        .find(|node| node.accesskit_node().role() == egui::accesskit::Role::Button)
        .unwrap()
        .click();
    harness.run();
}

#[test]
fn every_screen_in_the_sidebar_draws_something_of_its_own() {
    let mut harness = demo_app();
    assert!(harness.query_by_label("Conciliação").is_none());
    for (screen, shows) in [
        (
            "Lançar",
            "Gastos Dia-a-Dia - Débito — Ciclo 3 · 24/Fev a 23/Mar: restam",
        ),
        ("Contas", "Movimentos"),
        ("Orçamentos", "Comunicar Situação"),
    ] {
        open(&mut harness, screen);
        assert!(harness.query_by_label_contains("em construção").is_none());
        assert!(
            harness.query_by_label_contains(shows).is_some(),
            "{screen} should show {shows}"
        );
    }
}

#[test]
fn the_login_screen_switches_the_theme_too() {
    let launch = AppLaunchConfig::new(
        Arc::new(FixedClock(CivilDate::new(2027, 3, 10).unwrap())),
        Arc::new(SequentialIds::default()),
        oeconomicae_storage::platform_transport(),
    );
    let mut harness = Harness::new_ui_state(
        |ui, app: &mut OeconomicaeApp| app.show(ui),
        OeconomicaeApp::new(launch),
    );
    harness.run();
    assert!(harness.query_by_label("Entrar").is_some());
    assert!(!harness.ctx.global_style().visuals.dark_mode);
    harness.get_by_label("Tema: Claro").click();
    harness.run();
    assert!(harness.query_by_label("Tema: Escuro").is_some());
    assert!(harness.ctx.global_style().visuals.dark_mode);
}

#[test]
fn the_medium_font_draws_the_app_between_normal_and_large() {
    let mut harness = demo_app();
    open(&mut harness, "Preferências");
    let mut zoom = |size: &str| {
        // Through accesskit: a pointer click lands where the node would be without the zoom.
        harness
            .get_by_role_and_label(egui::accesskit::Role::RadioButton, size)
            .click_accesskit();
        harness.run();
        harness.ctx.zoom_factor()
    };
    let (large, medium, normal) = (zoom("Grande"), zoom("Média"), zoom("Normal"));
    assert!(normal < medium && medium < large);
}
