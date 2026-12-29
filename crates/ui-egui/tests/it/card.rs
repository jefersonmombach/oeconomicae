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
    let view = statement_view(&session, CARD, 1);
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
    let view = statement_view(&session, CARD, 2);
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
    let view = statement_view(&session, CARD, 1);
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
    let state = CardState {
        cycle: Some(1),
        ..CardState::default()
    };
    let mut harness = Harness::builder()
        .with_size(egui::vec2(1200.0, 700.0))
        .build_ui_state(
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
