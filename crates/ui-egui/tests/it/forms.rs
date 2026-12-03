use oeconomicae_engine::json;
use oeconomicae_model::*;
use oeconomicae_money::{CurrencyCode, Money};
use oeconomicae_time::{CivilDate, Cycle, FiscalYear};
use oeconomicae_ui_egui::forms::*;

fn d(y: i32, m: u8, day: u8) -> CivilDate {
    CivilDate::new(y, m, day).unwrap()
}

fn brl(minor: i128) -> Money {
    Money::new(minor, CurrencyCode::BRL)
}

#[test]
fn an_account_form_sends_amounts_and_card_details() {
    let mut draft = AccountDraft::new_account();
    draft.name = "Cartão".to_string();
    draft.is_card = true;
    draft.closing_day = "3".to_string();
    draft.due_day = "10".to_string();
    draft.paid_from = Some("p-1".to_string());
    draft.opening_balance = "1.234,56".to_string();
    assert_eq!(
        draft.params(),
        Ok(
            json!({"name": "Cartão", "kind": "card", "closingDay": 3, "dueDay": 10,
                  "paidFrom": "p-1", "openingBalance": "1234.56"})
        )
    );

    draft.due_day = "32".to_string();
    assert!(draft.params().is_err());
    draft.due_day = "10".to_string();
    draft.paid_from = None;
    assert!(draft.params().is_err());

    // A checking account sends none of the card's fields, whatever was typed in them.
    draft.is_card = false;
    let params = draft.params().unwrap();
    assert_eq!(params["kind"], "checking");
    assert!(params.get("closingDay").is_none() && params.get("paidFrom").is_none());
}

#[test]
fn editing_an_account_starts_from_its_values_and_keeps_its_id() {
    let account = MoneyAccount {
        id: AccountId::from_u128(7),
        name: "Cartão".to_string(),
        kind: AccountKind::Card {
            closing_day: 3,
            due_day: 10,
            paid_from: AccountId::from_u128(1),
        },
        opening_balance: brl(-50),
    };
    let draft = AccountDraft::from_account(&account);
    assert_eq!(draft.opening_balance, "-0,50");
    let params = draft.params().unwrap();
    assert_eq!(params["id"], AccountId::from_u128(7).to_string());
    assert_eq!(params["paidFrom"], AccountId::from_u128(1).to_string());
    assert_eq!(params["openingBalance"], "-0.50");
}

#[test]
fn a_section_form_sends_its_attributes_and_the_budget_only_when_checked() {
    let section = Section {
        id: SectionId::from_u128(5),
        name: "Combustível".to_string(),
        order: 4,
        display: SectionDisplay::Subsheet,
        direction: Direction::Out,
        means: AccountId::from_u128(1),
        settlement: Settlement::Immediate,
        budget: Some(brl(60_000)),
        installments_allowed: false,
    };
    let mut draft = SectionDraft::from_section(&section);
    assert_eq!(draft.budget, "600,00");
    assert_eq!(
        draft.params(),
        Ok(
            json!({"id": SectionId::from_u128(5).to_string(), "name": "Combustível",
                  "order": 4, "display": "subsheet", "direction": "out",
                  "means": AccountId::from_u128(1).to_string(), "settlement": "immediate",
                  "installmentsAllowed": false, "budget": "600.00"})
        )
    );
    draft.has_budget = false;
    draft.budget = "lixo".to_string();
    assert!(draft.params().unwrap().get("budget").is_none());

    let mut new = SectionDraft::new_section(3);
    assert_eq!(new.order, "3");
    assert!(new.params().is_err(), "a new section needs its means");
    new.means = Some("a".to_string());
    new.order = "-1".to_string();
    assert!(new.params().is_err());
}

#[test]
fn a_template_form_needs_a_section_and_an_amount() {
    let mut draft = TemplateDraft::new_template();
    draft.description = "Luz".to_string();
    draft.estimated = "180,00".to_string();
    assert!(draft.params().is_err());
    draft.section = Some("s-1".to_string());
    assert_eq!(
        draft.params(),
        Ok(json!({"section": "s-1", "description": "Luz", "flow": "out", "estimated": "180.00"}))
    );
}

#[test]
fn cycles_are_typed_as_dates_and_a_new_one_starts_the_day_after() {
    let calendar = FiscalYear::new(
        2027,
        vec![
            Cycle::new(d(2026, 12, 24), d(2027, 1, 27)).unwrap(),
            Cycle::new(d(2027, 1, 28), d(2027, 2, 24)).unwrap(),
        ],
    )
    .unwrap();
    let mut draft = YearDraft::from_calendar(&calendar);
    assert_eq!(draft.cycles[1].start, "28/01/2027");
    draft.add_cycle();
    assert_eq!(draft.cycles[2].start, "25/02/2027");
    draft.cycles[2].end = "26/03/2027".to_string();
    assert_eq!(
        draft.set_cycles_params(),
        Ok(json!({"cycles": [
            {"start": "2026-12-24", "end": "2027-01-27"},
            {"start": "2027-01-28", "end": "2027-02-24"},
            {"start": "2027-02-25", "end": "2027-03-26"},
        ]}))
    );
    draft.cycles[2].end = "31/02/2027".to_string();
    assert!(draft.set_cycles_params().is_err());
    draft.cycles.clear();
    assert!(draft.set_cycles_params().is_err());
}

#[test]
fn the_next_year_starts_the_day_after_with_the_next_label() {
    let calendar = FiscalYear::new(
        2027,
        vec![Cycle::new(d(2026, 12, 24), d(2027, 12, 23)).unwrap()],
    )
    .unwrap();
    let config = Configuration {
        currency: CurrencyCode::BRL,
        accounts: vec![],
        sections: vec![],
        templates: vec![],
    };
    let book = FiscalYearBook::configuring(HouseholdId::from_u128(1), calendar, config);
    let mut draft = YearDraft::next_after(&book);
    assert_eq!(draft.label, "2028");
    assert_eq!(draft.cycles[0].start, "24/12/2027");
    assert_eq!(
        draft.year_params(),
        Err("ciclo 1: falta a data de fim (dd/mm/aaaa)".to_string())
    );
    draft.cycles[0].end = "23/12/2028".to_string();
    assert_eq!(
        draft.year_params(),
        Ok(json!({"label": 2028, "cycles": [{"start": "2027-12-24", "end": "2028-12-23"}]}))
    );
    draft.label = "dois mil".to_string();
    assert!(draft.year_params().is_err());
}
