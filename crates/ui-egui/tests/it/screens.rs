//! Contas, Orçamentos and Lançar, from the demo household (today 10/03/2027, in cycle 3,
//! 24/Fev a 23/Mar: salary 5.000,00 received, market 234,50 on debit, 1.000,00 from the
//! reserve, all on 24/02; light 400,00 planned).

use std::sync::Arc;

use oeconomicae_engine::{FixedClock, Period, SequentialIds, Session};
use oeconomicae_model::{AccountId, SectionId};
use oeconomicae_money::{CurrencyCode, Money};
use oeconomicae_time::CivilDate;
use oeconomicae_ui_egui::accounts::{MovementLine, card_terms, movement_lines};
use oeconomicae_ui_egui::budgets::budget_tables;
use oeconomicae_ui_egui::quick_entry::{QuickEntryState, budget_hint};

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
        session.balance(CHECKING, d(2027, 3, 10)).unwrap(),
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
fn a_launch_shows_what_is_left_of_the_budget_it_counts_against() {
    let session = demo();
    let book = session.fiscal_year().unwrap();
    let today = d(2027, 3, 10);
    assert_eq!(
        budget_hint(&session, book, DEBIT, today).as_deref(),
        Some("Gastos Dia-a-Dia - Débito — Ciclo 3 · 24/Fev a 23/Mar: restam R$ 565,50")
    );
    // A card purchase made today goes to the open statement, paid in the next cycle.
    assert_eq!(
        budget_hint(&session, book, CREDIT, today).as_deref(),
        Some(
            "Gastos Dia-a-Dia - Crédito — fatura paga no Ciclo 4 · 24/Mar a 23/Abr: \
             restam R$ 1.200,00"
        )
    );
    // Principal has no budget.
    assert_eq!(budget_hint(&session, book, PRINCIPAL, today), None);
    // A card purchase in the last cycle belongs to the next year.
    assert_eq!(
        budget_hint(&session, book, CREDIT, d(2027, 12, 1)).as_deref(),
        Some("Esta data não conta em nenhum ciclo deste exercício.")
    );
}

#[test]
fn the_launch_form_keeps_its_section_and_date_and_says_what_was_recorded() {
    let mut state = QuickEntryState {
        draft: Some(oeconomicae_ui_egui::cycle::EntryDraft {
            id: None,
            section: Some(DEBIT.to_string()),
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
