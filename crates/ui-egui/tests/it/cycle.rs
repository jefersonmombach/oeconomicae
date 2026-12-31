use std::sync::Arc;

use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use oeconomicae_engine::{FixedClock, SequentialIds, Session, json};
use oeconomicae_model::{AccountId, Flow};
use oeconomicae_money::{CurrencyCode, Money};
use oeconomicae_time::{CivilDate, Cycle};
use oeconomicae_ui_egui::cycle::*;
use oeconomicae_ui_egui::theme::Tokens;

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
    assert_eq!(book.calendar().default_cycle_index(session.today()), 0);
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
            "Total",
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
    // Total: 1.500 carried + 5.000 + 1.000 in; 400 + 234,50 + (565,50 + 1.200 + 600) planned out,
    // 234,50 actual.
    let total = &rows[11];
    assert_eq!(
        (total.planned_in, total.planned_out),
        (brl(750_000), brl(300_000))
    );
    assert_eq!(
        (total.actual_in, total.actual_out),
        (brl(750_000), brl(23_450))
    );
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

/// The text in the field that has the keyboard focus, if any.
fn focused(harness: &Harness<'_, CycleState>) -> Vec<Option<String>> {
    harness
        .query_all_by_role(egui::accesskit::Role::TextInput)
        .filter(|node| node.accesskit_node().is_focused())
        .map(|node| node.accesskit_node().value())
        .collect()
}

fn type_in_focus(harness: &Harness<'_, CycleState>, text: &str) {
    harness
        .query_all_by_role(egui::accesskit::Role::TextInput)
        .find(|node| node.accesskit_node().is_focused())
        .unwrap()
        .type_text(text);
}

/// The Ciclo screen on cycle 2 (24/Jan a 23/Fev), which does not hold today (10/01/2027).
fn cycle_two() -> Harness<'static, CycleState> {
    let mut session = demo();
    let mut harness = Harness::builder()
        .with_size((1200.0, 2400.0))
        .build_ui_state(
            move |ui, state: &mut CycleState| {
                show(ui, &mut session, state, None, Tokens::light());
            },
            CycleState::default(),
        );
    harness.run();
    harness.state_mut().cycle = Some(1);
    harness.run();
    harness
}

#[test]
fn a_new_principal_item_is_dated_today_and_the_next_one_opens_on_its_description() {
    let mut harness = cycle_two();
    harness.get_by_label("Novo item no Principal").click();
    harness.run();
    let draft = harness.state().entry.clone().unwrap();
    assert_eq!((draft.cycle, draft.date.as_str()), (1, "10/01/2027"));
    type_in_focus(&harness, "Água");
    harness.run();
    // The demo has no Supabase: the save fails at once, and nothing waits for it.
    harness.state_mut().entry.as_mut().unwrap().planned = "95,40".to_string();
    harness.run();
    harness.get_by_label("Salvar item").click();
    harness.run();
    assert!(harness.state().error.is_some());
    assert_eq!(harness.state().after_save, None);

    // Sent, then saved: the next item opens, dated today, the cursor in its Descrição.
    let next = EntryDraft::new_in(Some("s".to_string()), 1, d(2027, 1, 10), Flow::Out);
    harness.state_mut().after_save = Some(AfterSave::NextEntry(next));
    harness.state_mut().on_saved();
    harness.run();
    let next = harness.state().entry.clone().unwrap();
    assert_eq!(
        (next.cycle, next.date.as_str(), next.description.as_str()),
        (1, "10/01/2027", "")
    );
    assert_eq!(focused(&harness), [Some(String::new())]);
    type_in_focus(&harness, "Gás");
    harness.run();
    assert_eq!(harness.state().entry.as_ref().unwrap().description, "Gás");
}

#[test]
fn a_subsheets_new_line_starts_on_today_in_its_date_and_goes_back_there_after_a_launch() {
    let mut harness = cycle_two();
    harness
        .query_all_by_label_contains("Gastos Dia-a-Dia - Débito ·")
        .find(|node| node.accesskit_node().label().is_some())
        .unwrap()
        .click();
    harness.run();
    assert_eq!(focused(&harness), [Some("10/01/2027".to_string())]);

    type_in_focus(&harness, "12022027");
    harness.run();
    let section = {
        let state = harness.state_mut();
        let (section, draft) = state.spending.iter_mut().next().unwrap();
        assert_eq!(draft.date, "12/02/2027");
        draft.description = "Feira".to_string();
        draft.planned = "80,00".to_string();
        section.clone()
    };
    harness.run();
    harness.get_by_label("Lançar").click();
    harness.run();
    assert!(harness.state().error.is_some());
    assert_eq!(harness.state().after_save, None);

    // Sent, then saved: a new line dated today, the cursor back in its date.
    harness.state_mut().after_save = Some(AfterSave::Spending(section.clone()));
    harness.state_mut().on_saved();
    harness.run();
    assert_eq!(focused(&harness), [Some("10/01/2027".to_string())]);
    assert_eq!(harness.state().spending[&section].date, "10/01/2027");
}

#[test]
fn a_printed_cycle_has_the_rows_of_the_screen_and_the_spendings() {
    use oeconomicae_ui_egui::print::{Choice, cycles_text, document, file_name};

    let session = demo();
    let account = default_account(session.fiscal_year().unwrap()).unwrap();
    let printed = document(
        &session,
        account,
        &Choice {
            cycles: [0, 1].into(),
            subsheets: true,
        },
    )
    .unwrap();
    assert_eq!(printed.parts.len(), 2);
    let part = &printed.parts[0];
    assert_eq!(part.title, "Ciclo 1 · 24/Dez a 23/Jan");

    let shown = rows(&session, account, 0).unwrap();
    let table = &part.tables[0];
    let labels: Vec<_> = table.rows.iter().map(|row| row.cells[1].clone()).collect();
    assert_eq!(
        labels,
        shown.iter().map(|r| r.label.clone()).collect::<Vec<_>>()
    );
    assert_eq!(
        table.rows[2].cells,
        ["Sim", "Salário", "5.000,00", "", "5.000,00", ""]
    );
    assert_eq!(table.rows[1].cells, ["", "Luz", "", "400,00", "", ""]);
    // Only the sub-sheets with spendings, under their budget.
    assert_eq!(part.tables.len(), 2);
    assert_eq!(
        part.tables[1].title,
        "Gastos Dia-a-Dia - Débito · orçamento R$ 800,00 · gasto R$ 234,50 · resta R$ 565,50"
    );

    assert_eq!(cycles_text(&[2].into(), 12), "Ciclo 3");
    assert_eq!(cycles_text(&[0, 2, 3].into(), 12), "Ciclos 1, 3 e 4");
    assert_eq!(cycles_text(&[0, 1].into(), 2), "Todos os 2 ciclos");
    assert_eq!(file_name(2027, &[2].into()), "oeconomicae-2027-ciclo-3.pdf");
    assert_eq!(
        file_name(2027, &[0, 2].into()),
        "oeconomicae-2027-ciclos.pdf"
    );
}
