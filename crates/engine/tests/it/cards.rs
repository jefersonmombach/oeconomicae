//! Card statements: opening one collects the card's purchases, items are checked and moved to
//! the next statement, paying settles everything at once, and installment purchases create
//! their parcels.

use std::sync::Arc;

use oeconomicae_engine::{EngineError, Session, Value};
use oeconomicae_model::{AccountId, AccountKind};
use oeconomicae_storage::{HttpRequest, Method};
use oeconomicae_time::{CivilDate, Cycle};
use serde_json::json;

use crate::support::{CHECKING, FakeTransport, HOUSEHOLD, PRINCIPAL, YEAR_2027, with_year};

const CARD: &str = "00000000-0000-0000-0000-000000000012";
const CREDIT: &str = "00000000-0000-0000-0000-000000000022";
const MARKET: &str = "00000000-0000-0000-0000-000000000060";
const STATEMENT_2: &str = "00000000-0000-0000-0000-000000000072";
const STATEMENT_3: &str = "00000000-0000-0000-0000-000000000073";

fn d(y: i32, m: u8, day: u8) -> CivilDate {
    CivilDate::new(y, m, day).unwrap()
}

/// Operating year 2027 in three cycles (24-Dez to 23-Jan, 24-Jan to 23-Feb, 24-Feb to 23-Mar):
/// a checking account, a card (closes on the 20th, due on the 28th) and its Crédito section
/// (installments allowed), and a purchase "Mercado" of 120,00 on 10-Jan. With `statements`,
/// the card has the statements due 28-Jan (with Mercado on it) and 28-Feb.
fn year_json(statements: bool, first_closed: bool) -> String {
    let closed = if first_closed {
        json!("2027-01-24T09:00:00+00:00")
    } else {
        Value::Null
    };
    let (rows, market_statement) = if statements {
        (
            json!([
                {"id": STATEMENT_2, "card_account_id": CARD, "closing_date": "2027-01-20",
                 "due_date": "2027-01-28", "paid_amount": null, "paid_at": null},
                {"id": STATEMENT_3, "card_account_id": CARD, "closing_date": "2027-02-20",
                 "due_date": "2027-02-28", "paid_amount": null, "paid_at": null},
            ]),
            json!(STATEMENT_2),
        )
    } else {
        (json!([]), Value::Null)
    };
    json!([{
        "id": YEAR_2027, "household_id": HOUSEHOLD, "label": 2027, "state": "operating",
        "cycles": [
            {"id": "00000000-0000-0000-0000-000000000002", "start_date": "2026-12-24", "end_date": "2027-01-23", "closed_at": closed},
            {"id": "00000000-0000-0000-0000-000000000003", "start_date": "2027-01-24", "end_date": "2027-02-23", "closed_at": null},
            {"id": "00000000-0000-0000-0000-000000000004", "start_date": "2027-02-24", "end_date": "2027-03-23", "closed_at": null},
        ],
        "money_accounts": [
            {"id": CHECKING, "name": "Conta", "kind": "checking", "closing_day": null,
             "due_day": null, "paid_from_account_id": null, "opening_balance": "1500.00"},
            {"id": CARD, "name": "Cartão", "kind": "card", "closing_day": 20, "due_day": 28,
             "paid_from_account_id": CHECKING, "opening_balance": "0.00"},
        ],
        "sections": [
            {"id": PRINCIPAL, "name": "Principal", "position": 0, "display": "principal_rows",
             "direction": "both", "means_account_id": CHECKING, "settlement": "on_execute",
             "budget": null, "installments_allowed": false},
            {"id": CREDIT, "name": "Crédito", "position": 1, "display": "subsheet",
             "direction": "out", "means_account_id": CARD, "settlement": "on_statement_payment",
             "budget": "900.00", "installments_allowed": true},
        ],
        "recurring_templates": [], "budgets": [], "statements": rows, "installment_plans": [],
        "entries": [
            {"id": MARKET, "section_id": CREDIT, "date": "2027-01-10", "description": "Mercado",
             "flow": "out", "planned": "120.00", "settled_amount": null, "settled_at": null,
             "statement_id": market_statement, "installment_plan_id": null,
             "installment_number": null, "installment_count": null, "checked": false},
        ],
        "transfers": [], "adjustments": [],
    }])
    .to_string()
}

fn card_year(statements: bool, first_closed: bool) -> (Session, Arc<FakeTransport>) {
    with_year("operating", &year_json(statements, first_closed))
}

fn sent(transport: &FakeTransport) -> Vec<HttpRequest> {
    transport.sent.lock().unwrap().clone()
}

fn only_body(transport: &FakeTransport) -> (HttpRequest, Value) {
    let requests = sent(transport);
    assert_eq!(requests.len(), 1, "{requests:?}");
    let body = serde_json::from_slice(requests[0].body.as_deref().unwrap()).unwrap();
    (requests[0].clone(), body)
}

fn refused(result: Result<Value, EngineError>) -> bool {
    matches!(
        result,
        Err(EngineError::InvalidParams(_) | EngineError::Model(_))
    )
}

#[test]
fn a_statement_falls_on_the_cards_due_and_closing_days() {
    let card = AccountKind::Card {
        closing_day: 20,
        due_day: 28,
        paid_from: AccountId::from_u128(1),
    };
    let cycle = Cycle::new(d(2027, 1, 24), d(2027, 2, 23)).unwrap();
    assert_eq!(
        oeconomicae_engine::default_statement_dates(card, cycle),
        Some((d(2027, 1, 20), d(2027, 1, 28)))
    );
    // A due day of 30 in a February cycle falls on the month's last day.
    let late = AccountKind::Card {
        closing_day: 31,
        due_day: 30,
        paid_from: AccountId::from_u128(1),
    };
    let february = Cycle::new(d(2027, 2, 24), d(2027, 3, 23)).unwrap();
    assert_eq!(
        oeconomicae_engine::default_statement_dates(late, february),
        Some((d(2027, 1, 31), d(2027, 2, 28)))
    );
    let checking = AccountKind::Checking;
    assert_eq!(
        oeconomicae_engine::default_statement_dates(checking, cycle),
        None
    );

    let (session, _) = card_year(false, false);
    let card_id = AccountId::new(uuid::Uuid::parse_str(CARD).unwrap());
    assert_eq!(
        session.default_statement(card_id, 1),
        Some((d(2027, 1, 20), d(2027, 1, 28)))
    );
}

#[test]
fn opening_a_statement_collects_the_purchases_it_pays() {
    let (mut session, transport) = card_year(false, false);
    // A purchase on 10-Jan counts in the cycle after it: the statement due 28-Jan.
    let result = session
        .dispatch(
            "statement.create",
            &json!({"card": CARD, "closing": "2027-01-20", "due": "2027-01-28"}),
        )
        .unwrap();
    assert_eq!(result["collected"], 1);
    let (request, args) = only_body(&transport);
    assert!(request.url.ends_with("/rest/v1/rpc/create_statement"));
    assert_eq!(args["p_card"], CARD);
    assert_eq!(args["p_due"], "2027-01-28");
    assert_eq!(args["p_entries"], json!([MARKET]));

    // A statement due in another cycle collects nothing.
    let (mut session, transport) = card_year(false, false);
    session
        .dispatch(
            "statement.create",
            &json!({"card": CARD, "closing": "2027-02-20", "due": "2027-02-28"}),
        )
        .unwrap();
    assert_eq!(only_body(&transport).1["p_entries"], json!([]));
}

#[test]
fn a_card_has_one_statement_per_cycle() {
    let (mut session, transport) = card_year(true, false);
    for params in [
        json!({"card": CARD, "closing": "2027-01-21", "due": "2027-01-29"}),
        json!({"card": CHECKING, "closing": "2027-03-01", "due": "2027-03-10"}),
        json!({"card": CARD, "closing": "2027-03-10", "due": "2027-03-01"}),
        json!({"card": CARD, "closing": "2027-04-10", "due": "2027-04-20"}),
    ] {
        assert!(
            refused(session.dispatch("statement.create", &params)),
            "{params}"
        );
    }
    assert!(sent(&transport).is_empty());
}

#[test]
fn items_are_checked_and_moved_to_the_next_statement() {
    let (mut session, transport) = card_year(true, false);
    session
        .dispatch("entry.check", &json!({"id": MARKET, "checked": true}))
        .unwrap();
    let (request, row) = only_body(&transport);
    assert_eq!(request.method, Method::Patch);
    assert_eq!(row["checked"], true);
    assert_eq!(row["statement_id"], STATEMENT_2);

    let (mut session, transport) = card_year(true, false);
    session
        .dispatch("entry.moveToNextStatement", &json!({"id": MARKET}))
        .unwrap();
    let (_, row) = only_body(&transport);
    assert_eq!(row["statement_id"], STATEMENT_3);
    // The purchase date does not change.
    assert_eq!(row["date"], "2027-01-10");

    // Without a next statement there is nowhere to move to.
    let (mut session, transport) = card_year(false, false);
    assert!(refused(
        session.dispatch("entry.moveToNextStatement", &json!({"id": MARKET}))
    ));
    assert!(refused(session.dispatch(
        "entry.check",
        &json!({"id": "00000000-0000-0000-0000-0000000000ff", "checked": true})
    )));
    assert!(sent(&transport).is_empty());
}

#[test]
fn a_purchase_dated_in_a_closed_cycle_is_still_checked_until_paid() {
    let (mut session, transport) = card_year(true, true);
    assert!(session.is_cycle_closed(0));
    session
        .dispatch("entry.check", &json!({"id": MARKET, "checked": true}))
        .unwrap();
    assert_eq!(sent(&transport).len(), 1);
    // A Principal item dated in the closed cycle stays locked.
    let (mut session, _) = card_year(true, true);
    assert!(refused(session.dispatch(
        "entry.add",
        &json!({"section": PRINCIPAL, "date": "2027-01-10", "description": "Água",
                "flow": "out", "planned": "95.00"}),
    )));
}

#[test]
fn paying_a_statement_settles_it_once() {
    let (mut session, transport) = card_year(true, false);
    session
        .dispatch(
            "statement.pay",
            &json!({"id": STATEMENT_2, "date": "2027-01-28"}),
        )
        .unwrap();
    let (request, args) = only_body(&transport);
    assert!(request.url.ends_with("/rest/v1/rpc/pay_statement"));
    assert_eq!(
        args,
        json!({"p_statement": STATEMENT_2, "p_date": "2027-01-28"})
    );
    let (mut session, _) = card_year(true, false);
    assert!(refused(session.dispatch(
        "statement.pay",
        &json!({"id": "00000000-0000-0000-0000-0000000000ff", "date": "2027-01-28"})
    )));
}

#[test]
fn an_installment_purchase_creates_its_parcels() {
    let (mut session, transport) = card_year(false, false);
    let result = session
        .dispatch(
            "installment.add",
            &json!({"section": CREDIT, "date": "2026-12-26", "description": "Geladeira",
                    "total": "300.01", "count": 2}),
        )
        .unwrap();
    assert_eq!(result["parcels"], 2);
    let (request, args) = only_body(&transport);
    assert!(
        request
            .url
            .ends_with("/rest/v1/rpc/create_installment_plan")
    );
    assert_eq!(args["p_plan"]["total"], "300.01");
    assert_eq!(args["p_plan"]["installment_count"], 2);
    let parcels = args["p_parcels"].as_array().unwrap();
    // The leftover centavo is on the first parcel. Parcel 1 is the purchase (paid in cycle 2),
    // parcel 2 is placed on cycle 2's first day (paid in cycle 3).
    assert_eq!(parcels[0]["planned"], "150.01");
    assert_eq!(parcels[1]["planned"], "150.00");
    assert_eq!(parcels[0]["date"], "2026-12-26");
    assert_eq!(parcels[1]["date"], "2027-01-24");
    assert_eq!(parcels[1]["installment_number"], 2);
    assert_eq!(parcels[1]["installment_plan_id"], result["id"]);
}

#[test]
fn installments_are_refused_where_they_cannot_go() {
    let (mut session, transport) = card_year(false, false);
    for params in [
        // Bought in the last cycle: even its first parcel is paid in the next year.
        json!({"section": CREDIT, "date": "2027-03-01", "description": "TV", "total": "900.00",
               "count": 2}),
        // Before the lead-in.
        json!({"section": CREDIT, "date": "2026-10-23", "description": "TV", "total": "900.00",
               "count": 2}),
        // Not a card section.
        json!({"section": PRINCIPAL, "date": "2027-01-25", "description": "TV",
               "total": "900.00", "count": 2}),
        json!({"section": CREDIT, "date": "2027-01-25", "description": "TV", "total": "900.00",
               "count": 1}),
        json!({"section": CREDIT, "date": "2027-01-25", "description": "TV", "total": "0.00",
               "count": 2}),
    ] {
        assert!(
            refused(session.dispatch("installment.add", &params)),
            "{params}"
        );
    }
    assert!(sent(&transport).is_empty());
}

#[test]
fn an_installment_purchase_keeps_the_parcels_paid_in_its_year() {
    let (mut session, transport) = card_year(false, false);
    // Bought in cycle 2: parcel 1 is paid in cycle 3, the last; parcels 2 and 3 in the next
    // year, which takes them when it starts.
    let result = session
        .dispatch(
            "installment.add",
            &json!({"section": CREDIT, "date": "2027-01-25", "description": "TV",
                    "total": "900.00", "count": 3}),
        )
        .unwrap();
    assert_eq!(result["parcels"], 1);
    assert_eq!(result["carried"], 2);
    let (_, args) = only_body(&transport);
    assert_eq!(args["p_plan"]["installment_count"], 3);
    let parcels = args["p_parcels"].as_array().unwrap();
    assert_eq!(parcels.len(), 1);
    assert_eq!(parcels[0]["installment_number"], 1);
    assert_eq!(parcels[0]["date"], "2027-01-25");
}

#[test]
fn a_card_purchase_from_the_lead_in_is_paid_in_the_first_cycle() {
    let (mut session, transport) = card_year(false, false);
    // 10-Dez-2026, before the year's first cycle (24-Dez): its statement is paid in 2027.
    session
        .dispatch(
            "entry.add",
            &json!({"section": CREDIT, "date": "2026-12-10", "description": "Presente",
                    "flow": "out", "planned": "80.00"}),
        )
        .unwrap();
    let (_, row) = only_body(&transport);
    assert_eq!(row["date"], "2026-12-10");

    let (mut session, transport) = card_year(false, false);
    session
        .dispatch(
            "installment.add",
            &json!({"section": CREDIT, "date": "2026-12-10", "description": "Fogão",
                    "total": "300.00", "count": 2}),
        )
        .unwrap();
    let (_, args) = only_body(&transport);
    let parcels = args["p_parcels"].as_array().unwrap();
    // Parcel 1 is paid in cycle 1, parcel 2 in cycle 2 (dated on cycle 1's first day).
    assert_eq!(parcels[0]["date"], "2026-12-10");
    assert_eq!(parcels[1]["date"], "2026-12-24");

    // Only card purchases come from before the year.
    let (mut session, transport) = card_year(false, false);
    assert!(refused(session.dispatch(
        "entry.add",
        &json!({"section": PRINCIPAL, "date": "2026-12-10", "description": "Luz",
                "flow": "out", "planned": "80.00"}),
    )));
    assert!(sent(&transport).is_empty());
}

#[test]
fn a_card_purchase_in_the_last_cycle_would_be_paid_after_the_year() {
    let (mut session, transport) = card_year(false, false);
    let refusal = session
        .dispatch(
            "entry.add",
            &json!({"section": CREDIT, "date": "2027-03-01", "description": "Cinema",
                    "flow": "out", "planned": "60.00"}),
        )
        .unwrap_err();
    assert!(
        refusal.to_string().contains("é paga no exercício seguinte"),
        "{refusal}"
    );
    assert!(sent(&transport).is_empty());
    session
        .dispatch(
            "entry.add",
            &json!({"section": CREDIT, "date": "2027-02-01", "description": "Cinema",
                    "flow": "out", "planned": "60.00"}),
        )
        .unwrap();
}

/// The card year with statements, the first one (due 28-Jan) already paid, and Mercado settled
/// by it; without `next`, the statement due 28-Feb is not open yet.
fn first_paid(next: bool) -> (Session, Arc<FakeTransport>) {
    let mut year: Value = serde_json::from_str(&year_json(true, false)).unwrap();
    year[0]["statements"][0]["paid_amount"] = json!("120.00");
    year[0]["statements"][0]["paid_at"] = json!("2027-01-28");
    year[0]["entries"][0]["settled_amount"] = json!("120.00");
    year[0]["entries"][0]["settled_at"] = json!("2027-01-28");
    if !next {
        year[0]["statements"].as_array_mut().unwrap().truncate(1);
    }
    with_year("operating", &year.to_string())
}

fn purchase(day: &str) -> Value {
    json!({"section": CREDIT, "date": day, "description": "Cinema", "flow": "out",
           "planned": "60.00"})
}

#[test]
fn a_new_purchase_goes_on_the_statement_that_pays_it() {
    // 15-Jan counts in cycle 2, whose statement (due 28-Jan) is open.
    let (mut session, transport) = card_year(true, false);
    session
        .dispatch("entry.add", &purchase("2027-01-15"))
        .unwrap();
    assert_eq!(only_body(&transport).1["statement_id"], STATEMENT_2);

    // Without statements yet, it waits for one.
    let (mut session, transport) = card_year(false, false);
    session
        .dispatch("entry.add", &purchase("2027-01-15"))
        .unwrap();
    assert_eq!(only_body(&transport).1["statement_id"], Value::Null);

    // That statement is paid: the purchase goes on the next one.
    let (mut session, transport) = first_paid(true);
    session
        .dispatch("entry.add", &purchase("2027-01-15"))
        .unwrap();
    assert_eq!(only_body(&transport).1["statement_id"], STATEMENT_3);

    // Paid, and no next one open yet: open it first.
    let (mut session, transport) = first_paid(false);
    assert!(refused(
        session.dispatch("entry.add", &purchase("2027-01-15"))
    ));
    assert!(sent(&transport).is_empty());
}

#[test]
fn parcels_go_on_the_statements_already_open() {
    let (mut session, transport) = card_year(true, false);
    session
        .dispatch(
            "installment.add",
            &json!({"section": CREDIT, "date": "2026-12-26", "description": "Geladeira",
                    "total": "300.01", "count": 2}),
        )
        .unwrap();
    let parcels = only_body(&transport).1["p_parcels"].clone();
    assert_eq!(parcels[0]["statement_id"], STATEMENT_2);
    assert_eq!(parcels[1]["statement_id"], STATEMENT_3);
}

#[test]
fn a_refusal_reads_as_the_rule_it_breaks() {
    let (mut session, _) = card_year(false, false);
    let err = session
        .dispatch("entry.moveToNextStatement", &json!({"id": MARKET}))
        .unwrap_err();
    assert_eq!(
        session.explain(&err),
        "abra antes a fatura seguinte deste cartão"
    );
}
