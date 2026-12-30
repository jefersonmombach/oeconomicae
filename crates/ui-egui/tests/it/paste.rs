//! The menu that a long touch opens on a text field, to paste into it.

use std::sync::Arc;

use egui::accesskit::Role;
use egui::{Event, Modifiers, PointerButton, Pos2, TouchDeviceId, TouchId, TouchPhase};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use oeconomicae_engine::{FixedClock, SequentialIds};
use oeconomicae_time::CivilDate;
use oeconomicae_ui_egui::paste::{ClipboardReader, OnRead, PASTE};
use oeconomicae_ui_egui::{AppLaunchConfig, OeconomicaeApp};

#[derive(Debug)]
struct Copied(Result<&'static str, &'static str>);

impl ClipboardReader for Copied {
    fn read(&self, on_read: OnRead) {
        on_read(self.0.map(str::to_string).map_err(str::to_string));
    }
}

fn app(copied: Result<&'static str, &'static str>, demo: bool) -> Harness<'static, OeconomicaeApp> {
    let mut launch = AppLaunchConfig::new(
        Arc::new(FixedClock(CivilDate::new(2027, 1, 10).unwrap())),
        Arc::new(SequentialIds::default()),
        oeconomicae_storage::platform_transport(),
    );
    launch.clipboard = Some(Arc::new(Copied(copied)));
    launch.demo = demo;
    let mut harness = Harness::builder().with_size((360.0, 740.0)).build_ui_state(
        |ui, app: &mut OeconomicaeApp| app.show(ui),
        OeconomicaeApp::new(launch),
    );
    harness.run();
    harness
}

/// A finger on `pos` for `steps` frames, with the events the browser's canvas gives egui.
fn touch(harness: &mut Harness<'_, OeconomicaeApp>, pos: Pos2, steps: usize) {
    for (phase, pressed) in [(TouchPhase::Start, true), (TouchPhase::End, false)] {
        harness.event(Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        });
        if !pressed {
            harness.event(Event::PointerGone);
        }
        harness.event(Event::Touch {
            device_id: TouchDeviceId(0),
            id: TouchId(0),
            phase,
            pos,
            force: None,
        });
        harness.run_steps(if pressed { steps } else { 2 });
    }
}

fn center(harness: &Harness<'_, OeconomicaeApp>, role: Role) -> Pos2 {
    harness
        .query_all_by(|node| node.role() == role)
        .next()
        .unwrap()
        .rect()
        .center()
}

/// Presses the first field with `role` and taps Colar.
fn paste_into(harness: &mut Harness<'_, OeconomicaeApp>, role: Role) {
    let field = center(harness, role);
    touch(harness, field, 8);
    let item = harness.get_by_label(PASTE).rect().center();
    touch(harness, item, 1);
    assert!(harness.query_by_label(PASTE).is_none(), "the menu closes");
}

fn value(harness: &Harness<'_, OeconomicaeApp>, role: Role) -> String {
    harness
        .query_all_by(|node| node.role() == role)
        .next()
        .and_then(|node| node.accesskit_node().value())
        .unwrap_or_default()
}

#[test]
fn a_long_touch_pastes_into_the_login_fields() {
    let mut harness = app(Ok("a@b.co"), false);
    paste_into(&mut harness, Role::TextInput);
    assert_eq!(value(&harness, Role::TextInput), "a@b.co");
    assert_eq!(value(&harness, Role::PasswordInput), "");

    paste_into(&mut harness, Role::PasswordInput);
    // Hidden, so only its length shows.
    assert_eq!(value(&harness, Role::PasswordInput).chars().count(), 6);
    assert_eq!(value(&harness, Role::TextInput), "a@b.co");
}

#[test]
fn the_menu_opens_only_for_a_long_touch_on_a_field() {
    let mut harness = app(Ok("x"), false);
    let field = center(&harness, Role::PasswordInput);
    touch(&mut harness, field, 1);
    assert!(harness.query_by_label(PASTE).is_none(), "a tap");
    let title = harness.get_by_label("Oeconomicae").rect().center();
    touch(&mut harness, title, 8);
    assert!(harness.query_by_label(PASTE).is_none(), "not a field");
    let button = harness.get_by_label("Saúde do app").rect().center();
    touch(&mut harness, button, 8);
    assert!(harness.query_by_label(PASTE).is_none(), "a button");
}

#[test]
fn the_other_screens_fields_are_pasted_into_too() {
    let mut harness = app(Ok("Padaria"), true);
    harness
        .get_by_role_and_label(Role::Button, "Lançar")
        .click_accesskit();
    harness.run();
    let count = |harness: &Harness<'_, OeconomicaeApp>| {
        harness
            .query_all_by(|node| {
                node.role() == Role::TextInput && node.value().as_deref() == Some("Padaria")
            })
            .count()
    };
    let field = harness
        .query_all_by(|node| {
            node.role() == Role::TextInput && node.value().unwrap_or_default().is_empty()
        })
        .next()
        .unwrap()
        .rect()
        .center();
    touch(&mut harness, field, 8);
    let item = harness.get_by_label(PASTE).rect().center();
    touch(&mut harness, item, 1);
    assert_eq!(count(&harness), 1);
}

#[test]
fn a_refused_or_empty_clipboard_is_told() {
    let mut refused = app(Err("O navegador não deixou colar"), false);
    paste_into(&mut refused, Role::PasswordInput);
    assert!(
        refused
            .query_by_label("O navegador não deixou colar")
            .is_some()
    );
    assert_eq!(value(&refused, Role::PasswordInput), "");

    let mut empty = app(Ok(""), false);
    paste_into(&mut empty, Role::PasswordInput);
    assert!(
        empty
            .query_by_label("Não há texto copiado para colar.")
            .is_some()
    );
}
