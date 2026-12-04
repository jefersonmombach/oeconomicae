//! The whole app drawn offscreen with the demo household, read through its accessibility tree.

use std::sync::Arc;

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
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
