use std::sync::Arc;

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use oeconomicae_engine::{FixedClock, SequentialIds, Session, YearData, json};
use oeconomicae_model::*;
use oeconomicae_money::{CurrencyCode, Money};
use oeconomicae_time::{CivilDate, Cycle, FiscalYear};
use oeconomicae_ui_egui::card::*;
use oeconomicae_ui_egui::theme::Tokens;

const CHECKING: AccountId = AccountId::from_u128(1);
const CARD: AccountId = AccountId::from_u128(2);
const PRINCIPAL: SectionId = SectionId::from_u128(10);
const CREDIT: SectionId = SectionId::from_u128(11);
const STATEMENT: StatementId = StatementId::from_u128(20);

fn d(y: i32, m: u8, day: u8) -> CivilDate {
    CivilDate::new(y, m, day).unwrap()
}

fn brl(minor: i128) -> Money {
    Money::new(minor, CurrencyCode::BRL)
}

fn purchase(id: u128, cycle: usize, day: CivilDate, description: &str, minor: i128) -> Entry {
    Entry::planned(
        EntryId::from_u128(id),
        CREDIT,
        cycle,
        day,
        description,
        Flow::Out,
        brl(minor),
    )
    .unwrap()
}

/// Three cycles from 24-Dez; a card that closes on the 20th and is due on the 28th; the
/// statement of cycle 2 (due 28-Jan) holds Mercado (checked) and parcel 1/2 of Geladeira;
/// Farmácia is in cycle 2 but not on it yet; Cinema is in cycle 3.
fn session() -> Session {
    let calendar = FiscalYear::new(
        2027,
        vec![
            Cycle::new(d(2026, 12, 24), d(2027, 1, 23)).unwrap(),
            Cycle::new(d(2027, 1, 24), d(2027, 2, 23)).unwrap(),
            Cycle::new(d(2027, 2, 24), d(2027, 3, 23)).unwrap(),
        ],
    )
    .unwrap();
    let config = Configuration {
        currency: CurrencyCode::BRL,
        accounts: vec![
            MoneyAccount {
                id: CHECKING,
                name: "Conta".to_string(),
                kind: AccountKind::Checking,
                opening_balance: brl(100_000),
            },
            MoneyAccount {
                id: CARD,
                name: "Cartão".to_string(),
                kind: AccountKind::Card {
                    closing_day: 20,
                    due_day: 28,
                    paid_from: CHECKING,
                },
                opening_balance: brl(0),
            },
        ],
        sections: vec![
            Section {
                id: PRINCIPAL,
                name: "Principal".to_string(),
                order: 0,
                display: SectionDisplay::PrincipalRows,
                direction: Direction::Both,
                means: CHECKING,
                settlement: Settlement::OnExecute,
                budget: None,
                installments_allowed: false,
            },
            Section {
                id: CREDIT,
                name: "Crédito".to_string(),
                order: 1,
                display: SectionDisplay::Subsheet,
                direction: Direction::Out,
                means: CARD,
                settlement: Settlement::OnStatementPayment,
                budget: Some(brl(90_000)),
                installments_allowed: true,
            },
        ],
        templates: vec![],
    };
    let mut book = FiscalYearBook::configuring(HouseholdId::from_u128(1), calendar, config);
    book.start().unwrap();
    let statement = Statement::new(STATEMENT, CARD, 1, d(2027, 1, 20), d(2027, 1, 28)).unwrap();
    let mut market = purchase(1, 1, d(2027, 1, 10), "Mercado", 12_000);
    market.statement = Some(STATEMENT);
    market.checked = true;
    let mut parcel = purchase(2, 1, d(2026, 12, 26), "Geladeira", 15_001);
    parcel.statement = Some(STATEMENT);
    parcel.installment = Some((
        InstallmentPlanId::from_u128(30),
        Installment::new(1, 2).unwrap(),
    ));
    let pharmacy = purchase(3, 1, d(2027, 1, 5), "Farmácia", 4_550);
    let cinema = purchase(4, 2, d(2027, 2, 1), "Cinema", 6_000);

    let mut session = Session::new(
        Arc::new(FixedClock(d(2027, 2, 1))),
        Arc::new(SequentialIds::default()),
        None,
    );
    session.show_year(
        book,
        YearData {
            entries: vec![market, parcel, pharmacy, cinema],
            statements: vec![statement],
            ..YearData::default()
        },
    );
    session
}

#[test]
fn a_statement_shows_what_it_pays_and_what_is_checked() {
    let session = session();
    assert_eq!(default_card(&session), Some(CARD));
    let view = statement_view(&session, CARD, 1).unwrap();
    assert_eq!(view.statement.map(|s| s.id()), Some(STATEMENT));
    let names: Vec<&str> = view.items.iter().map(|e| e.description.as_str()).collect();
    assert_eq!(names, ["Geladeira", "Farmácia", "Mercado"]);
    assert_eq!(view.total, brl(31_551));
    assert_eq!(view.checked, brl(12_000));
    assert_eq!((view.checked_count, view.waiting()), (1, 1));
    assert_eq!(parcel_label(&view.items[0]), "1/2");
    assert_eq!(parcel_label(&view.items[1]), "");
}

#[test]
fn without_a_statement_the_screen_offers_to_open_it_on_the_cards_days() {
    let session = session();
    let view = statement_view(&session, CARD, 2).unwrap();
    assert_eq!(view.statement, None);
    assert_eq!(view.items.len(), 1);
    assert_eq!(view.default_dates, Some((d(2027, 2, 20), d(2027, 2, 28))));
    let draft = OpenDraft::from_dates(view.default_dates);
    assert_eq!(
        (draft.closing.as_str(), draft.due.as_str()),
        ("20/02/2027", "28/02/2027")
    );
    assert_eq!(
        draft.params(CARD, 2),
        Ok(
            json!({"card": CARD.to_string(), "cycle": 2, "closing": "2027-02-20",
                   "due": "2027-02-28"})
        )
    );
    assert!(OpenDraft::default().params(CARD, 2).is_err());
}

#[test]
fn checking_corrects_only_the_amount() {
    let session = session();
    let view = statement_view(&session, CARD, 1).unwrap();
    let market = view
        .items
        .iter()
        .find(|e| e.description == "Mercado")
        .unwrap();
    assert_eq!(
        correction_params(market, "118,90"),
        Ok(
            json!({"id": EntryId::from_u128(1).to_string(), "cycle": 1, "date": "2027-01-10",
                  "description": "Mercado", "flow": "out", "planned": "118.90"})
        )
    );
    assert!(correction_params(market, "").is_err());
}

#[test]
fn an_installment_form_sends_the_total_and_the_count() {
    let mut draft = InstallmentDraft::new(Some(CREDIT.to_string()), 2, d(2027, 2, 1));
    draft.description = "Geladeira".to_string();
    draft.total = "3.000,01".to_string();
    draft.count = "10".to_string();
    assert_eq!(
        draft.params(),
        Ok(
            json!({"section": CREDIT.to_string(), "cycle": 2, "date": "2027-02-01",
                  "description": "Geladeira", "total": "3000.01", "count": 10})
        )
    );
    draft.count = "dez".to_string();
    assert!(draft.params().is_err());
}

#[test]
fn a_reloaded_year_keeps_the_card_and_cycle() {
    let mut state = CardState::default();
    state.on_year_loaded(2027);
    state.cycle = Some(2);
    state.correcting = Some(("x".to_string(), "1".to_string()));
    state.on_saved();
    assert_eq!((state.cycle, state.correcting.clone()), (Some(2), None));
    state.on_year_loaded(2027);
    assert_eq!(state.cycle, Some(2));
    state.on_year_loaded(2028);
    assert_eq!(state.cycle, None);
}

/// The Cartão screen on cycle 2's statement: Geladeira 1/2, Farmácia, Mercado.
fn screen(session: Session) -> Harness<'static, (Session, CardState)> {
    screen_sized(session, egui::vec2(1200.0, 700.0))
}

fn screen_sized(session: Session, size: egui::Vec2) -> Harness<'static, (Session, CardState)> {
    let state = CardState {
        cycle: Some(1),
        ..CardState::default()
    };
    let mut harness = Harness::builder().with_size(size).build_ui_state(
        |ui, (session, state): &mut (Session, CardState)| {
            show(ui, session, state, Tokens::light());
        },
        (session, state),
    );
    harness.run();
    harness
}

fn ask_to_delete(harness: &mut Harness<'_, (Session, CardState)>, row: usize) {
    harness
        .get_all_by_label("Excluir")
        .nth(row)
        .unwrap()
        .click();
    harness.run();
}

#[test]
fn deleting_an_item_asks_first_and_cancelling_keeps_it() {
    let mut harness = screen(session());
    assert_eq!(harness.query_all_by_label("Excluir").count(), 3);
    assert!(harness.query_by_label("Excluir lançamento?").is_none());

    ask_to_delete(&mut harness, 0);
    assert!(harness.query_by_label("Excluir lançamento?").is_some());
    assert!(
        harness
            .query_by_label("Geladeira · 26/12/2026 · R$ 150,01")
            .is_some()
    );
    assert!(
        harness
            .query_by_label_contains("Só a parcela 1/2")
            .is_some()
    );
    // Nothing was sent: this session is read-only, so a sent command leaves an error.
    assert_eq!(harness.state().1.error, None);

    harness.get_by_label("Cancelar").click();
    harness.run();
    assert!(harness.query_by_label("Excluir lançamento?").is_none());
    assert_eq!(harness.state().1.error, None);

    ask_to_delete(&mut harness, 0);
    harness.key_press(egui::Key::Escape);
    harness.run();
    assert!(harness.query_by_label("Excluir lançamento?").is_none());
    assert_eq!(harness.state().1.error, None);
}

#[test]
fn confirming_sends_the_deletion_of_the_chosen_item() {
    let mut harness = screen(session());
    ask_to_delete(&mut harness, 1);
    assert_eq!(harness.state().1.deleting, Some(EntryId::from_u128(3)));
    harness.get_by_label("Excluir lançamento").click();
    harness.run();
    assert!(harness.query_by_label("Excluir lançamento?").is_none());
    // The read-only session refuses the command, and the refusal is shown.
    let state = &harness.state().1;
    assert_eq!(state.deleting, None);
    assert!(state.error.is_some());
}

/// The descriptions listed for `search`, in `order`.
fn listed(view: &StatementView, search: &str, order: ItemOrder) -> Vec<String> {
    listed_items(&view.items, search, order)
        .iter()
        .map(|e| e.description.clone())
        .collect()
}

#[test]
fn items_are_ordered_by_date_description_and_amount_in_both_directions() {
    let mut view = statement_view(&session(), CARD, 1).unwrap();
    // A refund counts as negative; `Água` sorts with the letter A.
    let mut refund = purchase(5, 1, d(2027, 1, 5), "Água", 20_000);
    refund.flow = Flow::In;
    view.items.push(refund);

    let mut order = ItemOrder::default();
    let by_date = ["Geladeira", "Farmácia", "Água", "Mercado"];
    assert_eq!(listed(&view, "", order), by_date);
    order.click(SortColumn::Date);
    // The two items of the same day keep their order.
    let latest_first = ["Mercado", "Farmácia", "Água", "Geladeira"];
    assert_eq!(listed(&view, "", order), latest_first);
    order.click(SortColumn::Description);
    let by_name = ["Água", "Farmácia", "Geladeira", "Mercado"];
    assert_eq!(listed(&view, "", order), by_name);
    order.click(SortColumn::Amount);
    let cheapest_first = ["Água", "Farmácia", "Mercado", "Geladeira"];
    assert_eq!(listed(&view, "", order), cheapest_first);
    order.click(SortColumn::Amount);
    let dearest_first = ["Geladeira", "Mercado", "Farmácia", "Água"];
    assert_eq!(listed(&view, "", order), dearest_first);
}

#[test]
fn the_search_finds_items_by_date_description_or_amount() {
    let mut view = statement_view(&session(), CARD, 1).unwrap();
    view.items
        .push(purchase(5, 1, d(2027, 1, 15), "Viagem", 123_456));
    for (search, expected) in [
        ("  ", &["Geladeira", "Farmácia", "Mercado", "Viagem"][..]),
        ("FARMACIA", &["Farmácia"]),
        ("gela", &["Geladeira"]),
        ("05/01/2027", &["Farmácia"]),
        // From the day on: not the 15th.
        ("5/1", &["Farmácia"]),
        ("12/2026", &["Geladeira"]),
        ("1/2027", &["Farmácia", "Mercado", "Viagem"]),
        ("2026", &["Geladeira"]),
        ("45,50", &["Farmácia"]),
        ("R$ 150", &["Geladeira"]),
        ("1.234,56", &["Viagem"]),
        ("1234,5", &["Viagem"]),
        ("1234.56", &["Viagem"]),
        ("R$", &[]),
        ("cinema", &[]),
    ] {
        assert_eq!(
            listed(&view, search, ItemOrder::default()),
            expected,
            "{search:?}"
        );
    }
}

/// The dates shown, from the top row to the bottom one.
fn dates_on_screen(harness: &Harness<'_, (Session, CardState)>) -> Vec<&'static str> {
    let mut rows: Vec<(f32, &'static str)> = ["26/12/2026", "05/01/2027", "10/01/2027"]
        .into_iter()
        .filter_map(|date| Some((harness.query_by_label(date)?.rect().top(), date)))
        .collect();
    rows.sort_by(|a, b| a.0.total_cmp(&b.0));
    rows.into_iter().map(|(_, date)| date).collect()
}

#[test]
fn clicking_a_column_title_orders_the_rows() {
    let mut harness = screen(session());
    let by_date = ["26/12/2026", "05/01/2027", "10/01/2027"];
    assert_eq!(dates_on_screen(&harness), by_date);
    harness.get_by_label("Valor").click();
    harness.run();
    let cheapest_first = ["05/01/2027", "10/01/2027", "26/12/2026"];
    assert_eq!(dates_on_screen(&harness), cheapest_first);
    harness.get_by_label("Valor ⏶").click();
    harness.run();
    let dearest_first = ["26/12/2026", "10/01/2027", "05/01/2027"];
    assert_eq!(dates_on_screen(&harness), dearest_first);
}

#[test]
fn a_search_hides_the_other_rows_and_keeps_the_statements_total() {
    let mut harness = screen(session());
    let total = "Total R$ 315,51 · conferido R$ 120,00 (1 de 3 itens)";
    harness
        .get_by_role_and_label(egui::accesskit::Role::TextInput, "Buscar")
        .focus();
    harness.run();
    harness.event(egui::Event::Text("farmacia".to_string()));
    harness.run();
    assert_eq!(dates_on_screen(&harness), ["05/01/2027"]);
    assert!(
        harness
            .query_by_label("Busca: 1 de 3 itens · R$ 45,50")
            .is_some()
    );
    assert!(harness.query_by_label(total).is_some());
    // The buttons of the only row left act on its item.
    ask_to_delete(&mut harness, 0);
    assert_eq!(harness.state().1.deleting, Some(EntryId::from_u128(3)));
    harness.get_by_label("Cancelar").click();
    harness.run();

    harness.get_by_label("Limpar busca").click();
    harness.run();
    assert_eq!(dates_on_screen(&harness).len(), 3);

    harness.state_mut().1.search = "nada disso".to_string();
    harness.run();
    assert!(dates_on_screen(&harness).is_empty());
    assert!(
        harness
            .query_by_label("Nenhum item encontrado na busca.")
            .is_some()
    );
    assert!(harness.query_by_label(total).is_some());
}

#[test]
fn a_saved_change_keeps_the_search_and_the_order() {
    let mut state = CardState::default();
    state.on_year_loaded(2027);
    state.search = "mercado".to_string();
    state.order.click(SortColumn::Amount);
    let order = state.order;
    state.on_saved();
    state.on_year_loaded(2027);
    assert_eq!((state.search.as_str(), state.order), ("mercado", order));
    state.on_year_loaded(2028);
    assert_eq!(
        (state.search.as_str(), state.order),
        ("", ItemOrder::default())
    );
}

fn click(harness: &mut Harness<'_, (Session, CardState)>, label: &str) {
    harness.get_by_label(label).click();
    harness.run();
}

#[test]
fn a_new_purchase_goes_on_the_statement_chosen_at_the_top() {
    let mut harness = screen(session());
    assert!(harness.query_by_label("Nova compra parcelada").is_some());
    click(&mut harness, "Nova compra");
    // One form at a time: a save closes them all.
    assert!(harness.query_by_label("Nova compra parcelada").is_none());

    // Without an amount nothing is sent and the form stays.
    click(&mut harness, "Lançar compra");
    assert!(harness.state().1.error.is_some());

    for (field, text) in [("Descrição", "Padaria"), ("Valor (R$)", "1.234,56")] {
        harness
            .get_by_role_and_label(egui::accesskit::Role::TextInput, field)
            .focus();
        harness.run();
        harness.event(egui::Event::Text(text.to_string()));
        harness.run();
    }
    // The statement of cycle 2, though today (01/02/2027) is only the purchase's date.
    let draft = harness.state().1.purchase.clone().unwrap();
    assert_eq!(
        draft.command(),
        Ok((
            "entry.add",
            json!({"section": CREDIT.to_string(), "cycle": 1, "date": "2027-02-01",
                   "description": "Padaria", "flow": "out", "planned": "1234.56"})
        ))
    );

    // The read-only session refuses the command: the refusal is shown and nothing typed is lost.
    harness.state_mut().1.error = None;
    harness.run();
    click(&mut harness, "Lançar compra");
    assert!(harness.state().1.error.is_some());
    assert_eq!(harness.state().1.purchase, Some(draft));

    click(&mut harness, "Cancelar");
    assert_eq!(harness.state().1.purchase, None);
    assert!(harness.query_by_label("Nova compra").is_some());

    // Saving closes the form and stays on the statement.
    click(&mut harness, "Nova compra");
    harness.state_mut().1.on_saved();
    harness.run();
    let state = &harness.state().1;
    assert_eq!((state.purchase.is_none(), state.cycle), (true, Some(1)));
}

#[test]
fn a_paid_statement_takes_no_new_purchase() {
    let mut session = session();
    let book = session.fiscal_year().unwrap().clone();
    let mut data = session.year_data().unwrap().clone();
    for statement in &mut data.statements {
        statement.pay(d(2027, 1, 28), brl(27_001)).unwrap();
    }
    session.show_year(book, data);
    let mut harness = screen(session);
    click(&mut harness, "Nova compra");
    assert_eq!(harness.state().1.purchase, None);
}

#[test]
fn a_new_purchase_starts_in_the_section_that_is_not_for_installments() {
    let mut session = session();
    let mut config = session.fiscal_year().unwrap().config().clone();
    let calendar = session.fiscal_year().unwrap().calendar().clone();
    let data = session.year_data().unwrap().clone();
    let daily = SectionId::from_u128(12);
    let mut section = config.section(CREDIT).unwrap().clone();
    section.id = daily;
    section.name = "Dia a dia".to_string();
    section.order = 2;
    section.direction = Direction::Both;
    section.installments_allowed = false;
    config.sections.push(section);
    let mut book = FiscalYearBook::configuring(HouseholdId::from_u128(1), calendar, config);
    book.start().unwrap();
    session.show_year(book, data);

    let mut harness = screen(session);
    click(&mut harness, "Nova compra");
    // This section takes refunds too.
    click(&mut harness, "Estorno");
    let draft = harness.state().1.purchase.clone().unwrap();
    assert_eq!(
        (draft.section, draft.flow),
        (Some(daily.to_string()), Flow::In)
    );
}

#[test]
fn on_a_phone_the_items_fit_and_a_tap_brings_their_actions() {
    let mut harness = screen_sized(session(), egui::vec2(360.0, 1000.0));
    crate::narrow::assert_nothing_past_the_edge(&harness);
    assert!(harness.query_by_label("26/12/2026 · parcela 1/2").is_some());
    let waiting = "05/01/2027 · aguarda a fatura";
    assert!(harness.query_by_label(waiting).is_some());
    // The titles that order the table order the list too.
    click(&mut harness, "Valor");
    assert_eq!(harness.state().1.order.column, SortColumn::Amount);

    assert!(harness.query_by_label("Excluir").is_none());
    click(&mut harness, "Geladeira");
    crate::narrow::assert_nothing_past_the_edge(&harness);
    click(&mut harness, "Excluir");
    assert_eq!(harness.state().1.deleting, Some(EntryId::from_u128(2)));
    crate::narrow::assert_nothing_past_the_edge(&harness);
    click(&mut harness, "Cancelar");

    click(&mut harness, "Corrigir valor");
    let correcting = harness.state().1.correcting.clone().unwrap();
    assert_eq!(correcting.1, "150,01");
    crate::narrow::assert_nothing_past_the_edge(&harness);
    click(&mut harness, "Salvar");
    // No Supabase here: the command went out and was refused.
    assert!(harness.state_mut().1.error.take().is_some());
    // What was typed stays for another try.
    assert_eq!(harness.state().1.correcting, Some(correcting));

    harness.run();
    click(&mut harness, "Conferido: Geladeira");
    assert!(harness.state().1.error.is_some());
}

#[test]
fn a_paid_statement_on_a_phone_offers_no_actions() {
    let mut session = session();
    let book = session.fiscal_year().unwrap().clone();
    let mut data = session.year_data().unwrap().clone();
    data.entries.retain(|e| e.description == "Geladeira");
    data.entries[0].settle(d(2027, 1, 28), brl(15_001)).unwrap();
    session.show_year(book, data);
    let mut harness = screen_sized(session, egui::vec2(360.0, 1000.0));
    click(&mut harness, "Geladeira");
    assert!(harness.query_by_label("Autoria não registrada").is_some());
    assert!(harness.query_by_label("Corrigir valor").is_none());
    assert!(harness.query_by_label("Excluir").is_none());
}
