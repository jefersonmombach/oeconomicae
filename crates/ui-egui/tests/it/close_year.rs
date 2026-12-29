//! Closing the fiscal year in Configurações, after a confirmation.

use egui::accesskit::Role;
use oeconomicae_engine::{Value, json};
use oeconomicae_ui_egui::settings::close_note;

use crate::waiting::{App, year};

const CLOSE: &str = "Encerrar exercício";
const CONFIRM: &str = "Encerrar 2027";

/// Configurações with year 2027 in `state`, its only cycle closed or not.
fn settings(state: &str, cycle_closed: bool) -> App {
    let mut row: Value = year(false).parse().unwrap();
    row[0]["state"] = json!(state);
    if cycle_closed {
        row[0]["cycles"][0]["closed_at"] = json!("2027-01-28T09:00:00+00:00");
    }
    App::on_year("Configurações", &row.to_string())
}

#[test]
fn closing_the_year_asks_first() {
    let mut app = settings("operating", true);
    app.click(Role::Button, Some(CLOSE));
    assert!(app.shows("Esta ação não pode ser desfeita."));
    assert!(app.sent_urls().is_empty());

    app.click(Role::Button, Some("Cancelar"));
    assert_eq!(app.button(CONFIRM), None);
    assert!(app.sent_urls().is_empty());

    app.click(Role::Button, Some(CLOSE));
    app.click(Role::Button, Some(CONFIRM));
    let urls = app.sent_urls();
    assert_eq!(urls.len(), 1);
    assert!(urls[0].ends_with("/rpc/close_fiscal_year"), "{urls:?}");
}

#[test]
fn a_year_with_an_open_cycle_says_what_closing_waits_for() {
    let app = settings("operating", false);
    assert_eq!(app.button(CLOSE), Some(false));
    assert!(app.shows(&close_note(1)));
}

#[test]
fn a_closed_year_is_only_copied() {
    let app = settings("closed", true);
    assert!(app.shows("Exercício encerrado"));
    assert_eq!(app.button(CLOSE), None);
    assert_eq!(app.button("Reabrir para ajustes"), None);
    assert_eq!(app.button("Copiar para o próximo exercício"), Some(true));
}
