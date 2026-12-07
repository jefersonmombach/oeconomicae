use std::sync::Arc;

use oeconomicae_engine::{FixedClock, SequentialIds, Session, json};
use oeconomicae_model::{AccountId, Flow};
use oeconomicae_money::{CurrencyCode, Money};
use oeconomicae_time::{CivilDate, Cycle};
use oeconomicae_ui_egui::cycle::*;

fn d(y: i32, m: u8, day: u8) -> CivilDate {
    CivilDate::new(y, m, day).unwrap()
}

fn brl(minor: i128) -> Option<Money> {
    Some(Money::new(minor, CurrencyCode::BRL))
}

/// The demo household on 10-Jan-2027: cycle 1 runs from 24-Dez-2026 to 23-Jan-2027.
fn demo() -> Session {
    let mut session = Session::new(
        Arc::new(FixedClock(d(2027, 1, 10))),
        Arc::new(SequentialIds::default()),
        None,
    );
    session.load_demo().unwrap();
    session
}

#[test]
fn the_table_follows_the_spreadsheet() {
    let session = demo();
    let book = session.fiscal_year().unwrap();
    assert_eq!(default_cycle(book, session.today()), 0);
    let account = default_account(book).unwrap();
    assert_eq!(
        book.config().account(account).unwrap().name,
        "Conta Corrente"
    );

    let rows = rows(&session, account, 0).unwrap();
    let labels: Vec<&str> = rows.iter().map(|r| r.label.as_str()).collect();
    assert_eq!(
        labels,
        [
            "Saldo transferido do ciclo anterior",
            "Luz",
            "Salário",
            "Transferência de Fundo de Reserva",
            "Total gasto — Gastos Dia-a-Dia - Débito",
            "Total gasto — Gastos Dia-a-Dia - Crédito",
            "Total gasto — Despesas Parceladas",
            "Total gasto — Gastos Combustível",
            "Saldo restante do orçamento — Gastos Dia-a-Dia - Débito",
            "Saldo restante do orçamento — Gastos Dia-a-Dia - Crédito",
            "Saldo restante do orçamento — Gastos Combustível",
            "Saldo do ciclo",
        ]
    );
    // Saldo transferido is the opening balance in the first cycle.
    assert_eq!(
        (rows[0].planned_in, rows[0].actual_in),
        (brl(150_000), brl(150_000))
    );
    // A section's entries go in alphabetical order. The salary is executed: it shows in both columns, with a ticked box.
    assert!(matches!(
        rows[2].kind,
        RowKind::Entry {
            executable: true,
            executed: true,
            ..
        }
    ));
    assert_eq!(
        (rows[2].planned_in, rows[2].actual_in),
        (brl(500_000), brl(500_000))
    );
    // Luz is only planned.
    assert!(matches!(
        rows[1].kind,
        RowKind::Entry {
            executed: false,
            ..
        }
    ));
    assert_eq!(
        (rows[1].planned_out, rows[1].actual_out),
        (brl(40_000), None)
    );
    assert_eq!(rows[3].planned_in, brl(100_000));
    assert_eq!(
        (rows[4].planned_out, rows[4].actual_out),
        (brl(23_450), brl(23_450))
    );
    // Débito: 800,00 − 234,50.
    assert_eq!(rows[8].planned_out, brl(56_550));
    // 1.500 + 5.000 − 400 + 1.000 − 234,50 − (565,50 + 1.200 + 600) = 4.500,00 planned;
    // 1.500 + 5.000 + 1.000 − 234,50 = 7.265,50 actual.
    let balance = rows.last().unwrap();
    assert_eq!(
        (balance.planned_in, balance.actual_in),
        (brl(450_000), brl(726_550))
    );
}

#[test]
fn the_next_cycle_starts_from_this_ones_balance() {
    let session = demo();
    let account = default_account(session.fiscal_year().unwrap()).unwrap();
    let next = rows(&session, account, 1).unwrap();
    assert_eq!(
        (next[0].planned_in, next[0].actual_in),
        (brl(450_000), brl(726_550))
    );
    assert!(rows(&session, AccountId::from_u128(999), 0).is_err());
}

#[test]
fn executado_records_today_inside_the_viewed_cycle() {
    let cycle = Cycle::new(d(2027, 1, 24), d(2027, 2, 23)).unwrap();
    assert_eq!(execute_date(cycle, d(2027, 2, 1)), d(2027, 2, 1));
    assert_eq!(execute_date(cycle, d(2027, 1, 10)), d(2027, 1, 24));
    assert_eq!(execute_date(cycle, d(2027, 3, 5)), d(2027, 2, 23));
}

#[test]
fn the_default_cycle_outside_the_year_is_its_first_or_last() {
    let session = demo();
    let book = session.fiscal_year().unwrap();
    assert_eq!(default_cycle(book, d(2020, 1, 1)), 0);
    assert_eq!(default_cycle(book, d(2030, 1, 1)), 11);
    assert_eq!(default_cycle(book, d(2027, 2, 1)), 1);
}

#[test]
fn an_item_form_adds_or_updates() {
    let mut draft = EntryDraft::new_in(Some("s-1".to_string()), 1, d(2027, 1, 10), Flow::Out);
    assert_eq!(draft.date, "10/01/2027");
    draft.description = "Água".to_string();
    draft.planned = "95,40".to_string();
    assert_eq!(
        draft.command(),
        Ok((
            "entry.add",
            json!({"section": "s-1", "cycle": 1, "date": "2027-01-10", "description": "Água",
                   "flow": "out", "planned": "95.40"})
        ))
    );
    draft.section = None;
    assert!(draft.command().is_err());

    let session = demo();
    let light = session
        .year_data()
        .unwrap()
        .entries
        .iter()
        .find(|e| e.description == "Luz")
        .unwrap()
        .clone();
    let mut edit = EntryDraft::from_entry(&light);
    assert_eq!(edit.planned, "400,00");
    assert_eq!(edit.cycle, light.cycle);
    edit.planned = "342,00".to_string();
    // Moved to the next cycle.
    edit.cycle = light.cycle + 1;
    let (command, params) = edit.command().unwrap();
    assert_eq!(command, "entry.update");
    assert_eq!(params["id"], light.id.to_string());
    assert_eq!(params["planned"], "342.00");
    assert_eq!(params["cycle"], light.cycle + 1);
    assert!(params.get("section").is_none());
}

#[test]
fn transfer_and_close_forms_send_what_the_engine_takes() {
    let draft = TransferDraft {
        cycle: 3,
        from: Some("a".to_string()),
        to: Some("b".to_string()),
        date: "02/01/2027".to_string(),
        amount: "1.000,00".to_string(),
    };
    assert_eq!(
        draft.params(),
        Ok(
            json!({"cycle": 3, "date": "2027-01-02", "from": "a", "to": "b",
                   "amount": "1000.00"})
        )
    );
    assert!(TransferDraft::default().params().is_err());

    let account = AccountId::from_u128(1);
    let mut close = CloseDraft {
        bank_balance: "7.253,00".to_string(),
        reason: "  ".to_string(),
    };
    assert_eq!(
        close.params(0, account),
        Ok(
            json!({"cycle": 0, "account": account.to_string(), "bankBalance": "7253.00",
                  "reason": null})
        )
    );
    close.reason = "Tarifa".to_string();
    assert_eq!(close.params(0, account).unwrap()["reason"], "Tarifa");
    close.bank_balance = "sete mil".to_string();
    assert!(close.params(0, account).is_err());
}

#[test]
fn a_reloaded_year_keeps_the_chosen_cycle_and_another_year_resets_it() {
    let mut state = CycleState::default();
    state.on_year_loaded(2027);
    state.cycle = Some(3);
    state.close = Some(CloseDraft::default());
    state.on_saved();
    assert_eq!(state.cycle, Some(3));
    assert_eq!(state.close, None);
    state.on_year_loaded(2027);
    assert_eq!(state.cycle, Some(3));
    state.on_year_loaded(2028);
    assert_eq!(state.cycle, None);
}
