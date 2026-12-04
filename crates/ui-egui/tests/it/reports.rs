//! The Relatórios screen's lines, from the demo household (cycle 3, 24/Fev a 23/Mar 2027: salary
//! 5.000,00 received, light 400,00 planned, market 234,50 on debit, 1.000,00 from the reserve).

use std::sync::Arc;

use oeconomicae_engine::{FixedClock, Period, SequentialIds, Session};
use oeconomicae_model::Flow;
use oeconomicae_money::{CurrencyCode, Money};
use oeconomicae_time::CivilDate;
use oeconomicae_ui_egui::reports::{Line, LineKind, lines, started_cycles};

fn demo() -> Session {
    let today = CivilDate::new(2027, 3, 10).unwrap();
    let mut session = Session::new(
        Arc::new(FixedClock(today)),
        Arc::new(SequentialIds::default()),
        None,
    );
    session.load_demo().unwrap();
    session
}

fn line(kind: LineKind, label: &str, planned: i128, actual: i128) -> Line {
    Line {
        kind,
        label: label.to_string(),
        planned: Money::new(planned, CurrencyCode::BRL),
        actual: Money::new(actual, CurrencyCode::BRL),
    }
}

#[test]
fn inflows_and_outflows_list_the_sections_that_have_them_and_their_items() {
    let session = demo();
    let book = session.fiscal_year().unwrap();
    let report = session.report(Period::Cycle(2)).unwrap();
    use LineKind::*;
    assert_eq!(
        lines(book, &report, Flow::In),
        [
            line(Section, "Principal", 500_000, 500_000),
            line(Item, "Salário", 500_000, 500_000),
            line(Total, "Total de entradas", 500_000, 500_000),
        ]
    );
    assert_eq!(
        lines(book, &report, Flow::Out),
        [
            line(Section, "Principal", 40_000, 0),
            line(Item, "Luz", 40_000, 0),
            line(Section, "Gastos Dia-a-Dia - Débito", 23_450, 23_450),
            line(Item, "Mercado", 23_450, 23_450),
            line(Total, "Total de saídas", 63_450, 23_450),
        ]
    );
    // A cycle with nothing in it shows only the totals.
    let empty = session.report(Period::Cycle(0)).unwrap();
    assert_eq!(
        lines(book, &empty, Flow::Out),
        [line(Total, "Total de saídas", 0, 0)]
    );
}

#[test]
fn balances_are_shown_for_the_cycles_that_have_started() {
    let session = demo();
    let book = session.fiscal_year().unwrap();
    assert_eq!(started_cycles(book, session.today()), 3);
    assert_eq!(
        started_cycles(book, CivilDate::new(2026, 12, 1).unwrap()),
        0
    );
    let history = session.balance_history().unwrap();
    // Conta Corrente: 1.500,00 + 5.000,00 − 234,50 + 1.000,00 by the end of cycle 3.
    assert_eq!(
        history[0].closing[2],
        Money::new(726_550, CurrencyCode::BRL)
    );
}
