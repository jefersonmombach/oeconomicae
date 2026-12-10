//! Contas, Orçamentos and Lançar, from the demo household (today 10/03/2027, in cycle 3,
//! 24/Fev a 23/Mar: salary 5.000,00 received, market 234,50 on debit, 1.000,00 from the
//! reserve, all on 24/02; light 400,00 planned).

use std::sync::Arc;

use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use oeconomicae_engine::{FixedClock, Period, SequentialIds, Session, YearData};
use oeconomicae_model::{AccountId, Entry, EntryId, Flow, SectionId};
use oeconomicae_money::{CurrencyCode, Money};
use oeconomicae_time::CivilDate;
use oeconomicae_ui_egui::accounts::{MovementLine, card_terms, movement_lines};
use oeconomicae_ui_egui::budgets::{self, BudgetsState, budget_tables, situation_text};
use oeconomicae_ui_egui::quick_entry::{self, QuickEntryState, budget_hint, launched_in};
use oeconomicae_ui_egui::theme::Tokens;

const CHECKING: AccountId = AccountId::from_u128(1);
const CARD: AccountId = AccountId::from_u128(2);
const PRINCIPAL: SectionId = SectionId::from_u128(10);
const DEBIT: SectionId = SectionId::from_u128(11);
const CREDIT: SectionId = SectionId::from_u128(12);

fn d(y: i32, m: u8, day: u8) -> CivilDate {
    CivilDate::new(y, m, day).unwrap()
}

fn reais(minor: i128) -> Money {
    Money::new(minor, CurrencyCode::BRL)
}

fn demo() -> Session {
    let mut session = Session::new(
        Arc::new(FixedClock(d(2027, 3, 10))),
        Arc::new(SequentialIds::default()),
        None,
    );
    session.load_demo().unwrap();
    session
}

fn line(label: &str, origin: &str, amount: i128, balance: i128) -> MovementLine {
    MovementLine {
        date: d(2027, 2, 24),
        label: label.to_string(),
        origin: origin.to_string(),
        amount: reais(amount),
        balance: reais(balance),
    }
}

#[test]
fn the_checking_account_lists_its_movements_with_the_balance_after_each() {
    let session = demo();
    let book = session.fiscal_year().unwrap();
    let movements = session.movements(CHECKING).unwrap();
    let expected = [
        line("Salário", "Principal", 500_000, 650_000),
        line("Mercado", "Gastos Dia-a-Dia - Débito", -23_450, 626_550),
        line("Transferência de Fundo de Reserva", "", 100_000, 726_550),
    ];
    assert_eq!(movement_lines(book, &movements, Period::Cycle(2)), expected);
    assert_eq!(movement_lines(book, &movements, Period::Year), expected);
    // The planned light bill moves nothing yet, and the other cycles are empty.
    assert!(movement_lines(book, &movements, Period::Cycle(1)).is_empty());
    // The last line agrees with the balance the summary shows.
    assert_eq!(
        session.balance(CHECKING, usize::MAX).unwrap(),
        reais(726_550)
    );
}

#[test]
fn a_card_shows_its_terms_instead_of_a_balance() {
    let session = demo();
    let book = session.fiscal_year().unwrap();
    let kind = book.config().account(CARD).unwrap().kind;
    assert_eq!(
        card_terms(book, kind).as_deref(),
        Some("fatura fecha dia 20 e vence dia 28; paga pela Conta Corrente")
    );
    let checking = book.config().account(CHECKING).unwrap().kind;
    assert_eq!(card_terms(book, checking), None);
    assert!(session.movements(CARD).unwrap().is_empty());
}

#[test]
fn budgets_are_listed_cycle_by_cycle_for_the_sections_that_have_one() {
    let session = demo();
    let book = session.fiscal_year().unwrap();
    let tables = budget_tables(&session, book).unwrap();
    let names: Vec<_> = tables.iter().map(|t| t.section.as_str()).collect();
    assert_eq!(
        names,
        [
            "Gastos Dia-a-Dia - Débito",
            "Gastos Dia-a-Dia - Crédito",
            "Gastos Combustível"
        ]
    );
    let debit = &tables[0];
    assert!(!debit.card);
    assert!(tables[1].card);
    assert_eq!(debit.cycles.len(), 12);
    let (index, status) = debit.cycles[2];
    assert_eq!(index, 2);
    assert_eq!(status.budget, reais(80_000));
    assert_eq!(status.spent, reais(23_450));
    assert_eq!(status.remaining, reais(56_550));
}

#[test]
fn a_launch_goes_in_todays_cycle_and_shows_what_is_left_of_its_budget() {
    let session = demo();
    let book = session.fiscal_year().unwrap();
    // Today, 10-Mar, is in cycle 3.
    assert_eq!(session.suggested_cycle(DEBIT), Some(2));
    assert_eq!(
        budget_hint(&session, book, DEBIT, 2).as_deref(),
        Some("Gastos Dia-a-Dia - Débito — Ciclo 3 · 24/Fev a 23/Mar: restam R$ 565,50")
    );
    // A card purchase goes, unless the user picks another cycle, in the next one: its
    // statement is the open one.
    assert_eq!(session.suggested_cycle(CREDIT), Some(3));
    assert_eq!(
        budget_hint(&session, book, CREDIT, 3).as_deref(),
        Some(
            "Gastos Dia-a-Dia - Crédito — fatura paga no Ciclo 4 · 24/Mar a 23/Abr: \
             restam R$ 1.200,00"
        )
    );
    // Principal has no budget.
    assert_eq!(budget_hint(&session, book, PRINCIPAL, 2), None);
}

#[test]
fn the_launch_form_keeps_its_section_and_date_and_says_what_was_recorded() {
    let mut state = QuickEntryState {
        draft: Some(oeconomicae_ui_egui::cycle::EntryDraft {
            id: None,
            section: Some(DEBIT.to_string()),
            cycle: 2,
            date: "10/03/2027".to_string(),
            description: "Padaria ".to_string(),
            flow: oeconomicae_model::Flow::Out,
            planned: "12,50".to_string(),
        }),
        ..QuickEntryState::default()
    };
    // Another screen's save leaves the form alone.
    state.on_saved();
    assert_eq!(state.notice, None);
    assert_eq!(state.draft.as_ref().unwrap().description, "Padaria ");

    state.sending = true;
    state.on_saved();
    assert_eq!(
        state.notice.as_deref(),
        Some("Lançado: Padaria (R$ 12,50).")
    );
    assert!(state.focus_date);
    let draft = state.draft.as_ref().unwrap();
    assert_eq!(draft.section.as_deref(), Some(DEBIT.to_string().as_str()));
    assert_eq!(draft.date, "10/03/2027");
    assert!(draft.description.is_empty() && draft.planned.is_empty());

    state.on_failed("sem rede".to_string());
    assert_eq!(state.error, None);
    state.sending = true;
    state.on_failed("sem rede".to_string());
    assert_eq!(state.error.as_deref(), Some("sem rede"));
}

#[test]
fn after_a_launch_the_cursor_is_back_in_the_date_which_takes_digits_as_dd_mm_aaaa() {
    let state = QuickEntryState {
        draft: Some(oeconomicae_ui_egui::cycle::EntryDraft {
            id: None,
            section: Some(DEBIT.to_string()),
            cycle: 2,
            date: "10/03/2027".to_string(),
            description: String::new(),
            flow: oeconomicae_model::Flow::Out,
            planned: String::new(),
        }),
        focus_date: true,
        ..QuickEntryState::default()
    };
    let mut session = demo();
    let mut harness = Harness::new_ui_state(
        move |ui, state: &mut QuickEntryState| {
            quick_entry::show(ui, &mut session, state, Tokens::light());
        },
        state,
    );
    harness.run();
    let focused = || {
        harness
            .query_all_by_role(egui::accesskit::Role::TextInput)
            .filter(|node| node.accesskit_node().is_focused())
            .map(|node| node.accesskit_node().value())
            .collect::<Vec<_>>()
    };
    assert_eq!(focused(), [Some("10/03/2027".to_string())]);
    assert!(!harness.state().focus_date);

    // The whole date is selected: typing replaces it, and the digits get their slashes.
    harness
        .query_all_by_role(egui::accesskit::Role::TextInput)
        .find(|node| node.accesskit_node().is_focused())
        .unwrap()
        .type_text("06122027");
    harness.run();
    assert_eq!(harness.state().draft.as_ref().unwrap().date, "06/12/2027");
}

#[test]
fn the_launch_screen_scrolls_when_it_is_taller_than_the_window() {
    let mut session = demo();
    let mut harness = Harness::builder().with_size((600.0, 200.0)).build_ui_state(
        move |ui, state: &mut QuickEntryState| {
            quick_entry::show(ui, &mut session, state, Tokens::light());
        },
        QuickEntryState::default(),
    );
    harness.run();
    let top = |harness: &Harness<'_, QuickEntryState>| {
        harness
            .get_by_label_contains("Lançamentos de ")
            .accesskit_node()
            .raw_bounds()
            .map(|rect| rect.y0)
    };
    let before = top(&harness).unwrap();
    harness
        .get_by_label_contains("Lançamentos de ")
        .scroll_down();
    harness.run();
    let after = top(&harness).unwrap();
    assert!(after < before, "the list moved from {before} to {after}");
}

#[test]
fn the_launch_screen_lists_its_section_and_cycle_the_latest_date_first() {
    let mut session = demo();
    let book = session.fiscal_year().unwrap().clone();
    let mut data: YearData = session.year_data().unwrap().clone();
    // Cycle 3 (index 2) already has Mercado on debit, dated 24/02.
    let entry = |id, section, cycle, date, description: &str| {
        Entry::planned(
            EntryId::from_u128(id),
            section,
            cycle,
            date,
            description,
            Flow::Out,
            reais(1_000),
        )
        .unwrap()
    };
    data.entries.extend([
        entry(50, DEBIT, 2, d(2027, 3, 1), "Feira"),
        entry(51, DEBIT, 2, d(2027, 3, 5), "Padaria"),
        // Dated in another cycle's days, recorded in this one.
        entry(52, DEBIT, 2, d(2027, 1, 2), "Farmácia"),
        entry(53, DEBIT, 1, d(2027, 3, 8), "Outro ciclo"),
    ]);
    session.show_year(book, data);
    let names = |section, cycle| {
        launched_in(&session, section, cycle)
            .into_iter()
            .map(|e| e.description)
            .collect::<Vec<_>>()
    };
    assert_eq!(names(DEBIT, 2), ["Padaria", "Feira", "Mercado", "Farmácia"]);
    assert_eq!(names(DEBIT, 1), ["Outro ciclo"]);
    // The same date: the one recorded last first.
    assert_eq!(names(PRINCIPAL, 2), ["Luz", "Salário"]);
}

#[test]
fn the_situation_tells_debit_sections_in_the_cycle_and_card_ones_in_the_next() {
    let session = demo();
    let book = session.fiscal_year().unwrap();
    let tables = budget_tables(&session, book).unwrap();
    let all: Vec<_> = tables.iter().collect();
    let text = situation_text(&all, book, 2).unwrap();
    assert_eq!(
        text,
        "Situação dos orçamentos:\n\
         \nGastos Dia-a-Dia - Débito (Ciclo 3 · 24/Fev a 23/Mar)\n  Orçamento: R$ 800,00\n  \
         Gasto: R$ 234,50\n  Resta: R$ 565,50\n\
         \nGastos Dia-a-Dia - Crédito (Ciclo 4 · 24/Mar a 23/Abr)\n  Orçamento: R$ 1.200,00\n  \
         Gasto: R$ 0,00\n  Resta: R$ 1.200,00\n\
         \nGastos Combustível (Ciclo 3 · 24/Fev a 23/Mar)\n  Orçamento: R$ 600,00\n  \
         Gasto: R$ 0,00\n  Resta: R$ 600,00\n"
    );
    // Only the checked sections.
    let debit: Vec<_> = tables.iter().filter(|t| !t.card).take(1).collect();
    assert_eq!(
        situation_text(&debit, book, 2).unwrap(),
        "Situação dos orçamentos:\n\
         \nGastos Dia-a-Dia - Débito (Ciclo 3 · 24/Fev a 23/Mar)\n  Orçamento: R$ 800,00\n  \
         Gasto: R$ 234,50\n  Resta: R$ 565,50\n"
    );
    // Nothing checked, or a cycle outside the year: nothing to tell.
    assert_eq!(situation_text(&[], book, 2), None);
    assert_eq!(situation_text(&all, book, 99), None);
}

#[test]
fn orcamentos_copies_the_chosen_cycles_situation_from_the_top() {
    let session = demo();
    let mut harness = Harness::new_ui_state(
        move |ui, state: &mut BudgetsState| budgets::show(ui, &session, state, Tokens::light()),
        BudgetsState {
            year: Some(2027),
            ..BudgetsState::default()
        },
    );
    harness.run();
    // One button for the page, not one per cycle row; it starts on today's cycle.
    assert_eq!(harness.state().cycle, Some(2));
    harness.get_by_label("Comunicar Situação").click();
    harness.run();
    assert!(harness.state().copied);
    harness.get_by_label("Texto copiado. Cole onde quiser.");

    harness.get_by_value("Ciclo 3 · 24/Fev a 23/Mar").click();
    harness.run();
    // The option in the open list (the table's rows say the same).
    harness
        .query_all_by_label("Ciclo 5 · 24/Abr a 23/Mai")
        .find(|node| node.accesskit_node().role() != egui::accesskit::Role::Label)
        .unwrap()
        .click();
    harness.run();
    assert_eq!(harness.state().cycle, Some(4));
    assert!(!harness.state().copied);

    // Unchecking every section leaves nothing to tell.
    for label in [
        "Gastos Dia-a-Dia - Débito",
        "Gastos Dia-a-Dia - Crédito (próximo ciclo)",
        "Gastos Combustível",
    ] {
        // The checkbox (the tables' headings say the same).
        harness
            .query_all_by_label(label)
            .find(|node| node.accesskit_node().role() == egui::accesskit::Role::CheckBox)
            .unwrap()
            .click();
        harness.run();
    }
    assert_eq!(harness.state().left_out.len(), 3);
    assert!(
        harness
            .get_by_label("Comunicar Situação")
            .accesskit_node()
            .is_disabled()
    );

    // A reload of the same year keeps the choices; another year starts over.
    let state = harness.state_mut();
    state.on_year_loaded(2027);
    assert_eq!(state.cycle, Some(4));
    assert_eq!(state.left_out.len(), 3);
    state.on_year_loaded(2028);
    assert_eq!(state.cycle, None);
    assert!(state.left_out.is_empty());
}
