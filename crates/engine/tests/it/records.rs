//! Records of an operating year: entries and "Executado", transfers, budgets, recurring items
//! and closing a cycle. Each change is checked before one request writes it; closed cycles are
//! locked.

use std::sync::Arc;

use oeconomicae_engine::{EngineError, Session, SessionEvent, Value};
use oeconomicae_storage::{HttpRequest, Method};
use serde_json::json;

use crate::support::{CHECKING, FakeTransport, HOUSEHOLD, PRINCIPAL, YEAR_2027, with_year};

const FUND: &str = "00000000-0000-0000-0000-000000000011";
const DEBIT: &str = "00000000-0000-0000-0000-000000000021";
const SALARY: &str = "00000000-0000-0000-0000-000000000050";
const LIGHT: &str = "00000000-0000-0000-0000-000000000051";
const CYCLE_1: &str = "00000000-0000-0000-0000-000000000002";
const CYCLE_2: &str = "00000000-0000-0000-0000-000000000003";

/// Operating year 2027 (cycles 24-Dez to 27-Jan and 28-Jan to 24-Feb): checking account
/// (1.500,00) and Fundo (10.000,00); Principal (on Executado) and Débito (immediate, budget
/// 600,00, overridden to 550,00 in cycle 2); template "Luz"; salary 5.000,00 executed on 26-Dez
/// and light 400,00 planned on 28-Dez. With `first_closed`, cycle 1 is closed.
fn year_json(first_closed: bool) -> String {
    let closed = if first_closed {
        json!("2027-01-28T09:00:00+00:00")
    } else {
        Value::Null
    };
    json!([{
        "id": YEAR_2027, "household_id": HOUSEHOLD, "label": 2027, "state": "operating",
        "cycles": [
            {"id": CYCLE_1, "start_date": "2026-12-24", "end_date": "2027-01-27", "closed_at": closed},
            {"id": CYCLE_2, "start_date": "2027-01-28", "end_date": "2027-02-24", "closed_at": null},
        ],
        "money_accounts": [
            {"id": CHECKING, "name": "Conta", "kind": "checking", "closing_day": null,
             "due_day": null, "paid_from_account_id": null, "opening_balance": "1500.00"},
            {"id": FUND, "name": "Fundo", "kind": "checking", "closing_day": null,
             "due_day": null, "paid_from_account_id": null, "opening_balance": "10000.00"},
        ],
        "sections": [
            {"id": PRINCIPAL, "name": "Principal", "position": 0, "display": "principal_rows",
             "direction": "both", "means_account_id": CHECKING, "settlement": "on_execute",
             "budget": null, "installments_allowed": false},
            {"id": DEBIT, "name": "Débito", "position": 1, "display": "subsheet",
             "direction": "out", "means_account_id": CHECKING, "settlement": "immediate",
             "budget": "600.00", "installments_allowed": false},
        ],
        "recurring_templates": [
            {"id": "00000000-0000-0000-0000-000000000030", "section_id": PRINCIPAL,
             "description": "Luz", "flow": "out", "estimated": "180.00"},
        ],
        "budgets": [{"cycle_id": CYCLE_2, "section_id": DEBIT, "amount": "550.00"}],
        "statements": [], "installment_plans": [],
        "entries": [
            {"id": SALARY, "cycle_id": CYCLE_1, "section_id": PRINCIPAL, "date": "2026-12-26", "description": "Salário",
             "flow": "in", "planned": "5000.00", "settled_amount": "5000.00",
             "settled_at": "2026-12-26", "statement_id": null, "installment_plan_id": null,
             "installment_number": null, "installment_count": null},
            {"id": LIGHT, "cycle_id": CYCLE_1, "section_id": PRINCIPAL, "date": "2026-12-28", "description": "Luz",
             "flow": "out", "planned": "400.00", "settled_amount": null, "settled_at": null,
             "statement_id": null, "installment_plan_id": null, "installment_number": null,
             "installment_count": null},
        ],
        "transfers": [], "adjustments": [],
    }])
    .to_string()
}

fn operating(first_closed: bool) -> (Session, Arc<FakeTransport>) {
    with_year("operating", &year_json(first_closed))
}

fn sent(transport: &FakeTransport) -> Vec<HttpRequest> {
    transport.sent.lock().unwrap().clone()
}

fn only_request(transport: &FakeTransport) -> HttpRequest {
    let requests = sent(transport);
    assert_eq!(requests.len(), 1, "{requests:?}");
    requests[0].clone()
}

fn body(request: &HttpRequest) -> Value {
    serde_json::from_slice(request.body.as_deref().unwrap()).unwrap()
}

fn refused(result: Result<Value, EngineError>) -> bool {
    matches!(
        result,
        Err(EngineError::InvalidParams(_) | EngineError::Model(_))
    )
}

#[test]
fn a_spending_in_an_immediate_section_counts_at_once() {
    let (mut session, transport) = operating(false);
    session
        .dispatch(
            "entry.add",
            &json!({"section": DEBIT, "cycle": 0, "date": "2027-01-05", "description": "Padaria",
                    "flow": "out", "planned": "23.40"}),
        )
        .unwrap();
    let request = only_request(&transport);
    assert_eq!(request.method, Method::Post);
    assert!(request.url.ends_with("/rest/v1/entries"));
    let row = body(&request);
    assert_eq!(row["planned"], "23.40");
    assert_eq!(row["settled_amount"], "23.40");
    assert_eq!(row["settled_at"], "2027-01-05");
}

#[test]
fn a_principal_item_stays_planned_until_executed() {
    let (mut session, transport) = operating(false);
    session
        .dispatch(
            "entry.add",
            &json!({"section": PRINCIPAL, "cycle": 0, "date": "2027-01-10", "description": "Água",
                    "flow": "out", "planned": "95.00"}),
        )
        .unwrap();
    let row = body(&only_request(&transport));
    assert_eq!(row["settled_amount"], Value::Null);

    let (mut session, transport) = operating(false);
    session
        .dispatch("entry.execute", &json!({"id": LIGHT, "date": "2027-01-12"}))
        .unwrap();
    let request = only_request(&transport);
    assert_eq!(request.method, Method::Patch);
    assert!(request.url.ends_with(&format!("entries?id=eq.{LIGHT}")));
    let row = body(&request);
    assert_eq!(row["settled_amount"], "400.00");
    assert_eq!(row["settled_at"], "2027-01-12");
}

#[test]
fn the_actual_amount_follows_the_planned_one_once_executed() {
    let (mut session, transport) = operating(false);
    session
        .dispatch(
            "entry.update",
            &json!({"id": SALARY, "cycle": 0, "date": "2026-12-26", "description": "Salário",
                    "flow": "in", "planned": "5123.45"}),
        )
        .unwrap();
    let row = body(&only_request(&transport));
    assert_eq!(row["planned"], "5123.45");
    assert_eq!(row["settled_amount"], "5123.45");
    assert_eq!(row["settled_at"], "2026-12-26");

    let (mut session, transport) = operating(false);
    session
        .dispatch("entry.unexecute", &json!({"id": SALARY}))
        .unwrap();
    let row = body(&only_request(&transport));
    assert_eq!(row["settled_amount"], Value::Null);
    assert_eq!(row["settled_at"], Value::Null);
}

#[test]
fn executado_only_applies_where_the_section_settles_on_it() {
    let (mut session, transport) = operating(false);
    for (id, params) in [
        // Already executed, or not executed.
        ("entry.execute", json!({"id": SALARY, "date": "2027-01-02"})),
        ("entry.unexecute", json!({"id": LIGHT})),
        // A cycle the year does not have.
        (
            "entry.add",
            json!({"section": PRINCIPAL, "cycle": 2, "date": "2027-01-05", "description": "Gás",
                             "flow": "out", "planned": "10.00"}),
        ),
        // Débito settles immediately; it has no Executado.
        (
            "entry.add",
            json!({"section": DEBIT, "cycle": 0, "date": "2027-01-05", "description": "Pix",
                             "flow": "in", "planned": "10.00"}),
        ),
        (
            "entry.add",
            json!({"section": PRINCIPAL, "cycle": 0, "date": "2027-01-05", "description": "",
                             "flow": "out", "planned": "10.00"}),
        ),
        (
            "entry.remove",
            json!({"id": "00000000-0000-0000-0000-0000000000ff"}),
        ),
    ] {
        assert!(refused(session.dispatch(id, &params)), "{id} {params}");
    }
    assert!(sent(&transport).is_empty());
}

#[test]
fn a_closed_cycle_is_locked() {
    let (mut session, transport) = operating(true);
    assert!(session.is_cycle_closed(0));
    for (id, params) in [
        ("entry.execute", json!({"id": LIGHT, "date": "2027-01-12"})),
        ("entry.unexecute", json!({"id": SALARY})),
        ("entry.remove", json!({"id": LIGHT})),
        (
            "entry.add",
            json!({"section": PRINCIPAL, "cycle": 0, "date": "2027-01-10", "description": "Água",
                             "flow": "out", "planned": "95.00"}),
        ),
        // Changing an entry of the closed cycle, or moving it out.
        (
            "entry.update",
            json!({"id": LIGHT, "cycle": 0, "date": "2027-01-27", "description": "Luz",
                                "flow": "out", "planned": "400.00"}),
        ),
        (
            "entry.update",
            json!({"id": LIGHT, "cycle": 1, "date": "2026-12-28", "description": "Luz",
                                "flow": "out", "planned": "400.00"}),
        ),
        (
            "transfer.add",
            json!({"cycle": 0, "date": "2027-01-02", "from": FUND, "to": CHECKING,
                                "amount": "100.00"}),
        ),
        (
            "budget.set",
            json!({"section": DEBIT, "cycle": 0, "amount": "100.00"}),
        ),
        ("cycle.addRecurring", json!({"cycle": 0})),
        (
            "cycle.close",
            json!({"cycle": 0, "account": CHECKING, "bankBalance": "6500.00"}),
        ),
    ] {
        assert!(refused(session.dispatch(id, &params)), "{id} {params}");
    }
    assert!(sent(&transport).is_empty());
    // The next cycle is open, whatever the date of what goes in it.
    session
        .dispatch(
            "entry.add",
            &json!({"section": PRINCIPAL, "cycle": 1, "date": "2027-01-10", "description": "Água",
                    "flow": "out", "planned": "95.00"}),
        )
        .unwrap();
    let row = body(&only_request(&transport));
    assert_eq!(row["cycle_id"], CYCLE_2);
    assert_eq!(row["date"], "2027-01-10");
}

#[test]
fn a_record_goes_in_the_cycle_it_is_recorded_in_whatever_its_date() {
    let (mut session, transport) = operating(false);
    // A spending of cycle 2 dated before the year, and a transfer of cycle 1 dated after it.
    session
        .dispatch(
            "entry.add",
            &json!({"section": DEBIT, "cycle": 1, "date": "2026-11-30", "description": "Padaria",
                    "flow": "out", "planned": "23.40"}),
        )
        .unwrap();
    let row = body(&only_request(&transport));
    assert_eq!(row["cycle_id"], CYCLE_2);
    assert_eq!(row["settled_at"], "2026-11-30");

    let (mut session, transport) = operating(false);
    session
        .dispatch(
            "transfer.add",
            &json!({"cycle": 0, "date": "2027-03-01", "from": FUND, "to": CHECKING,
                    "amount": "100.00"}),
        )
        .unwrap();
    assert_eq!(body(&only_request(&transport))["cycle_id"], CYCLE_1);

    // An item moves to another open cycle.
    let (mut session, transport) = operating(false);
    session
        .dispatch(
            "entry.update",
            &json!({"id": LIGHT, "cycle": 1, "date": "2026-12-28", "description": "Luz",
                    "flow": "out", "planned": "400.00"}),
        )
        .unwrap();
    let request = only_request(&transport);
    assert_eq!(request.method, Method::Patch);
    assert_eq!(body(&request)["cycle_id"], CYCLE_2);
    assert_eq!(body(&request)["date"], "2026-12-28");
}

#[test]
fn a_transfer_is_one_record_between_two_accounts() {
    let (mut session, transport) = operating(false);
    assert!(refused(session.dispatch(
        "transfer.add",
        &json!({"cycle": 0, "date": "2027-01-02", "from": FUND, "to": FUND, "amount": "100.00"}),
    )));
    assert!(refused(session.dispatch(
        "transfer.add",
        &json!({"cycle": 0, "date": "2027-01-02", "from": FUND, "to": CHECKING, "amount": "0.00"}),
    )));
    session
        .dispatch(
            "transfer.add",
            &json!({"cycle": 0, "date": "2027-01-02", "from": FUND, "to": CHECKING, "amount": "1000.00"}),
        )
        .unwrap();
    let row = body(&only_request(&transport));
    assert_eq!(row["from_account_id"], FUND);
    assert_eq!(row["to_account_id"], CHECKING);
    assert_eq!(row["amount"], "1000.00");
}

#[test]
fn a_cycles_budget_is_set_once_and_then_changed() {
    let (mut session, transport) = operating(false);
    assert!(refused(session.dispatch(
        "budget.set",
        &json!({"section": PRINCIPAL, "cycle": 0, "amount": "100.00"}),
    )));
    assert!(refused(session.dispatch(
        "budget.set",
        &json!({"section": DEBIT, "cycle": 5, "amount": "100.00"}),
    )));
    session
        .dispatch(
            "budget.set",
            &json!({"section": DEBIT, "cycle": 0, "amount": "700.00"}),
        )
        .unwrap();
    let request = only_request(&transport);
    assert_eq!(request.method, Method::Post);
    let row = body(&request);
    assert_eq!(row["cycle_id"], CYCLE_1);
    assert_eq!(row["amount"], "700.00");

    let (mut session, transport) = operating(false);
    session
        .dispatch(
            "budget.set",
            &json!({"section": DEBIT, "cycle": 1, "amount": "500.00"}),
        )
        .unwrap();
    let request = only_request(&transport);
    assert_eq!(request.method, Method::Patch);
    assert!(request.url.contains(&format!("cycle_id=eq.{CYCLE_2}")));
    assert!(request.url.contains(&format!("section_id=eq.{DEBIT}")));
    assert_eq!(body(&request), json!({"amount": "500.00"}));
}

#[test]
fn recurring_items_are_added_once_per_cycle() {
    let (mut session, transport) = operating(false);
    // Cycle 1 already has "Luz".
    assert_eq!(
        session.dispatch("cycle.addRecurring", &json!({"cycle": 0})),
        Ok(json!({"added": 0}))
    );
    assert!(sent(&transport).is_empty());
    assert_eq!(
        session.dispatch("cycle.addRecurring", &json!({"cycle": 1})),
        Ok(json!({"added": 1}))
    );
    let rows = body(&only_request(&transport));
    assert_eq!(rows[0]["description"], "Luz");
    assert_eq!(rows[0]["date"], "2027-01-28");
    assert_eq!(rows[0]["planned"], "180.00");
    assert_eq!(rows[0]["settled_amount"], Value::Null);
}

#[test]
fn a_cycle_closes_against_the_bank_balance() {
    let (mut session, transport) = operating(false);
    // Cycle 2 cannot close before cycle 1, and only a checking account is checked against
    // the bank.
    assert!(refused(session.dispatch(
        "cycle.close",
        &json!({"cycle": 1, "account": CHECKING, "bankBalance": "6500.00"}),
    )));
    assert!(refused(session.dispatch(
        "cycle.close",
        &json!({"cycle": 0, "account": PRINCIPAL, "bankBalance": "6500.00"}),
    )));
    // 1.500,00 + 5.000,00 executed = 6.500,00; the bank says 6.487,50.
    let err = session
        .dispatch(
            "cycle.close",
            &json!({"cycle": 0, "account": CHECKING, "bankBalance": "6487.50"}),
        )
        .unwrap_err();
    let message = err.to_string();
    assert!(
        message.contains("R$ 6.500,00") && message.contains("R$ -12,50"),
        "{message}"
    );
    assert!(sent(&transport).is_empty());

    session
        .dispatch(
            "cycle.close",
            &json!({"cycle": 0, "account": CHECKING, "bankBalance": "6487.50",
                    "reason": "Tarifa"}),
        )
        .unwrap();
    let request = only_request(&transport);
    assert!(request.url.ends_with("/rest/v1/rpc/close_cycle"));
    assert_eq!(
        body(&request),
        json!({"p_cycle": CYCLE_1, "p_account": CHECKING, "p_bank_balance": "6487.50",
               "p_reason": "Tarifa"})
    );
    transport.answer(200, "-12.50");
    assert_eq!(session.poll(), vec![SessionEvent::Saved]);
}

#[test]
fn a_configuring_year_takes_no_records() {
    let (mut session, transport) = with_year(
        "configuring",
        &crate::support::year_2027("configuring", true),
    );
    assert!(matches!(
        session.dispatch(
            "entry.add",
            &json!({"section": PRINCIPAL, "cycle": 0, "date": "2027-01-10", "description": "Água",
                    "flow": "out", "planned": "95.00"}),
        ),
        Err(EngineError::CommandDisabled { .. })
    ));
    assert!(sent(&transport).is_empty());
}

#[test]
fn the_cycle_view_reads_entries_budgets_and_balances_per_cycle() {
    use oeconomicae_model::SectionId;

    let (session, _) = operating(false);
    let principal = SectionId::new(uuid::Uuid::parse_str(PRINCIPAL).unwrap());
    let debit = SectionId::new(uuid::Uuid::parse_str(DEBIT).unwrap());
    let checking = oeconomicae_model::AccountId::new(uuid::Uuid::parse_str(CHECKING).unwrap());
    let names: Vec<String> = session
        .entries_in(principal, 0)
        .into_iter()
        .map(|e| e.description)
        .collect();
    assert_eq!(names, ["Salário", "Luz"]);
    assert!(session.entries_in(principal, 1).is_empty());
    // The default budget in cycle 1, the override in cycle 2; Principal has none.
    let minor = |cycle| {
        session
            .budget_status(debit, cycle)
            .unwrap()
            .map(|s| s.budget.minor())
    };
    assert_eq!((minor(0), minor(1)), (Some(60_000), Some(55_000)));
    assert_eq!(session.budget_status(principal, 0), Ok(None));
    assert_eq!(session.balance(checking, 0).map(|m| m.minor()), Ok(650_000));
}
