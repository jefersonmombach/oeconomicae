//! The year boundary: a year copied from another loads that one while it configures, opens its
//! accounts with that year's closing balances, and starts only once that year is over, taking
//! the installment parcels still to pay.

use std::sync::Arc;

use oeconomicae_engine::{Session, Value};
use oeconomicae_model::AccountId;
use oeconomicae_money::{CurrencyCode, Money};
use oeconomicae_storage::HttpRequest;
use serde_json::json;

use crate::support::{FakeTransport, HOUSEHOLD, configured, session_json};

const YEAR_2027: &str = "00000000-0000-0000-0000-000000002027";
const YEAR_2028: &str = "00000000-0000-0000-0000-000000002028";
const CHECKING: &str = "00000000-0000-0000-0000-000000000010";
const CARD: &str = "00000000-0000-0000-0000-000000000012";
const PRINCIPAL: &str = "00000000-0000-0000-0000-000000000020";
const CREDIT: &str = "00000000-0000-0000-0000-000000000022";
const PLAN: &str = "00000000-0000-0000-0000-000000000080";
const CHECKING_28: &str = "00000000-0000-0000-0000-000000000110";
const CARD_28: &str = "00000000-0000-0000-0000-000000000112";
const PRINCIPAL_28: &str = "00000000-0000-0000-0000-000000000120";
const CREDIT_28: &str = "00000000-0000-0000-0000-000000000122";
const CYCLE_1: &str = "00000000-0000-0000-0000-000000000002";
const CYCLE_3: &str = "00000000-0000-0000-0000-000000000004";
const CYCLE_28_1: &str = "00000000-0000-0000-0000-000000000102";
const CYCLE_28_2: &str = "00000000-0000-0000-0000-000000000103";

fn brl(text: &str) -> Money {
    Money::from_decimal_str(text, CurrencyCode::BRL).unwrap()
}

fn entry(
    id: u32,
    cycle: &str,
    section: &str,
    date: &str,
    what: &str,
    flow: &str,
    amount: &str,
) -> Value {
    json!({"id": format!("00000000-0000-0000-0000-{id:012}"), "cycle_id": cycle,
           "section_id": section,
           "date": date, "description": what, "flow": flow, "planned": amount,
           "settled_amount": amount, "settled_at": date, "statement_id": null,
           "installment_plan_id": null, "installment_number": null, "installment_count": null,
           "checked": false})
}

/// 2027 in three cycles, all closed when `closed`: 1.500,00 in the checking account, a salary of
/// 5.000,00 and a sofa bought in five parcels of 100,00 in February, the first in cycle 3, paid
/// on 28-Feb (unpaid when `unpaid`).
fn year_2027(closed: bool, unpaid: bool) -> String {
    let closed_at = if closed {
        json!("2027-03-25T09:00:00+00:00")
    } else {
        Value::Null
    };
    let mut parcel = entry(81, CYCLE_3, CREDIT, "2027-02-10", "Sofá", "out", "100.00");
    parcel["installment_plan_id"] = json!(PLAN);
    parcel["installment_number"] = json!(1);
    parcel["installment_count"] = json!(5);
    parcel["settled_at"] = json!("2027-02-28");
    if unpaid {
        parcel["settled_at"] = Value::Null;
        parcel["settled_amount"] = Value::Null;
    }
    json!([{
        "id": YEAR_2027, "household_id": HOUSEHOLD, "label": 2027, "state": "operating",
        "copied_from": null,
        "cycles": [
            {"id": CYCLE_1, "start_date": "2026-12-24", "end_date": "2027-01-23", "closed_at": "2027-01-24T09:00:00+00:00"},
            {"id": "00000000-0000-0000-0000-000000000003", "start_date": "2027-01-24", "end_date": "2027-02-23", "closed_at": "2027-02-24T09:00:00+00:00"},
            {"id": CYCLE_3, "start_date": "2027-02-24", "end_date": "2027-03-23", "closed_at": closed_at},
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
        "recurring_templates": [], "budgets": [], "statements": [],
        "installment_plans": [
            {"id": PLAN, "section_id": CREDIT, "purchase_date": "2027-02-10",
             "description": "Sofá", "total": "500.00", "installment_count": 5},
        ],
        "entries": [
            entry(70, CYCLE_1, PRINCIPAL, "2027-01-05", "Salário", "in", "5000.00"),
            parcel,
        ],
        "transfers": [], "adjustments": [],
    }])
    .to_string()
}

/// 2028, configuring, copied from 2027: two cycles, and the accounts and sections copied from
/// 2027's (the checking account's opening balance is the stale copy). Without `keep_credit`
/// its Crédito section is a new one.
fn year_2028(keep_credit: bool) -> String {
    let credit_origin = if keep_credit {
        json!(CREDIT)
    } else {
        Value::Null
    };
    json!([{
        "id": YEAR_2028, "household_id": HOUSEHOLD, "label": 2028, "state": "configuring",
        "copied_from": YEAR_2027,
        "cycles": [
            {"id": CYCLE_28_1, "start_date": "2027-03-24", "end_date": "2027-04-23", "closed_at": null},
            {"id": CYCLE_28_2, "start_date": "2027-04-24", "end_date": "2027-05-23", "closed_at": null},
        ],
        "money_accounts": [
            {"id": CHECKING_28, "name": "Conta", "kind": "checking", "closing_day": null,
             "due_day": null, "paid_from_account_id": null, "opening_balance": "1500.00",
             "copied_from": CHECKING},
            {"id": CARD_28, "name": "Cartão", "kind": "card", "closing_day": 20, "due_day": 28,
             "paid_from_account_id": CHECKING_28, "opening_balance": "0.00", "copied_from": CARD},
        ],
        "sections": [
            {"id": PRINCIPAL_28, "name": "Principal", "position": 0, "display": "principal_rows",
             "direction": "both", "means_account_id": CHECKING_28, "settlement": "on_execute",
             "budget": null, "installments_allowed": false, "copied_from": PRINCIPAL},
            {"id": CREDIT_28, "name": "Crédito", "position": 1, "display": "subsheet",
             "direction": "out", "means_account_id": CARD_28, "settlement": "on_statement_payment",
             "budget": "900.00", "installments_allowed": true, "copied_from": credit_origin},
        ],
        "recurring_templates": [], "budgets": [], "statements": [], "installment_plans": [],
        "entries": [], "transfers": [], "adjustments": [],
    }])
    .to_string()
}

fn years_list() -> String {
    json!([
        {"id": YEAR_2028, "household_id": HOUSEHOLD, "label": 2028, "state": "configuring",
         "cycles": [{"start_date": "2027-03-24", "end_date": "2027-04-23"},
                    {"start_date": "2027-04-24", "end_date": "2027-05-23"}]},
        {"id": YEAR_2027, "household_id": HOUSEHOLD, "label": 2027, "state": "operating",
         "cycles": [{"start_date": "2026-12-24", "end_date": "2027-03-23"}]},
    ])
    .to_string()
}

fn sent(transport: &FakeTransport) -> Vec<HttpRequest> {
    transport.sent.lock().unwrap().clone()
}

/// Signed in with 2028 (`current`) shown, and the request for 2027 on its way.
fn opening_2028(current: &str) -> (Session, Arc<FakeTransport>) {
    let transport = FakeTransport::holding();
    let mut session = configured(transport.clone());
    session
        .dispatch(
            "auth.signIn",
            &json!({"email": "ana@example.test", "password": "segredo"}),
        )
        .unwrap();
    transport.answer(200, &session_json("tok", "ref"));
    session.poll();
    transport.answer(200, &crate::support::households("owner"));
    session.poll();
    // The year list, then 2027 (it holds today); the user then opens 2028, being configured.
    transport.answer(200, &years_list());
    session.poll();
    transport.answer(200, &year_2027(true, false));
    session.poll();
    assert_eq!(session.overview().fiscal_year, Some(2027));
    transport.sent.lock().unwrap().clear();
    session
        .dispatch("year.open", &json!({"id": YEAR_2028}))
        .unwrap();
    transport.answer(200, current);
    session.poll();
    assert_eq!(session.overview().fiscal_year, Some(2028));
    (session, transport)
}

/// As `opening_2028`, with 2027 (`previous`) loaded too.
fn with_2027(current: &str, previous: &str) -> (Session, Arc<FakeTransport>) {
    let (mut session, transport) = opening_2028(current);
    transport.answer(200, previous);
    session.poll();
    transport.sent.lock().unwrap().clear();
    (session, transport)
}

fn start(session: &mut Session) -> Result<Value, String> {
    session
        .dispatch("year.start", &json!({}))
        .map_err(|err| err.to_string())
}

#[test]
fn a_copied_year_being_configured_loads_the_year_it_came_from() {
    let (mut session, transport) = opening_2028(&year_2028(true));
    let requests = sent(&transport);
    let last = requests.last().unwrap();
    assert!(
        last.url.contains(&format!("id=eq.{YEAR_2027}")),
        "{}",
        last.url
    );
    assert!(session.overview().loading_year, "starting waits for it");
    assert!(start(&mut session).is_err());

    transport.answer(200, &year_2027(true, false));
    session.poll();
    assert!(!session.overview().loading_year);
    assert_eq!(session.previous_year_label(), Some(2027));
    assert_eq!(session.previous_year_open_cycles(), Some(0));
    // 1.500,00 + 5.000,00 − 100,00: the stale 1.500,00 is replaced when the year starts.
    let checking = AccountId::new(CHECKING_28.parse().unwrap());
    assert!(session.is_carried(checking));
    assert_eq!(session.carried_opening(checking), Some(brl("6400.00")));
}

#[test]
fn starting_takes_the_parcels_still_to_pay() {
    let (mut session, transport) = with_2027(&year_2028(true), &year_2027(true, false));
    start(&mut session).unwrap();
    let requests = sent(&transport);
    assert_eq!(requests.len(), 1);
    assert!(requests[0].url.ends_with("/rest/v1/rpc/start_fiscal_year"));
    let args: Value = serde_json::from_slice(requests[0].body.as_deref().unwrap()).unwrap();

    let plans = args["p_plans"].as_array().unwrap();
    assert_eq!(plans.len(), 1);
    assert_eq!(plans[0]["continues"], PLAN);
    assert_eq!(plans[0]["section_id"], CREDIT_28);
    assert_eq!(plans[0]["purchase_date"], "2027-02-10");
    assert_eq!(plans[0]["installment_count"], 5);
    assert_eq!(plans[0]["fiscal_year_id"], YEAR_2028);

    // Parcels 2 and 3 go in 2028's two cycles, dated on the purchase; 4 and 5 wait for 2029.
    let parcels = args["p_parcels"].as_array().unwrap();
    let numbers: Vec<_> = parcels.iter().map(|p| &p["installment_number"]).collect();
    assert_eq!(numbers, [2, 3]);
    assert_eq!(parcels[0]["cycle_id"], CYCLE_28_1);
    assert_eq!(parcels[1]["cycle_id"], CYCLE_28_2);
    assert!(parcels.iter().all(|p| p["date"] == "2027-02-10"));
    assert!(parcels.iter().all(|p| p["planned"] == "100.00"
        && p["section_id"] == CREDIT_28
        && p["installment_plan_id"] == plans[0]["id"]));
}

#[test]
fn a_year_starts_only_once_the_one_it_came_from_is_over() {
    let open = start(&mut with_2027(&year_2028(true), &year_2027(false, false)).0).unwrap_err();
    assert!(open.contains("feche todos os ciclos de 2027"), "{open}");

    let unpaid = start(&mut with_2027(&year_2028(true), &year_2027(true, true)).0).unwrap_err();
    assert!(
        unpaid.contains("2027 tem 1 compra no cartão ainda não paga"),
        "{unpaid}"
    );

    // The section the parcels were bought on was not copied.
    let section = start(&mut with_2027(&year_2028(false), &year_2027(true, false)).0).unwrap_err();
    assert!(section.contains("a seção Crédito"), "{section}");

    // The checking account was replaced by a new one, so its 6.400,00 would be lost.
    let dropped = year_2028(true).replace(
        &format!("\"copied_from\":\"{CHECKING}\""),
        "\"copied_from\":null",
    );
    assert_ne!(dropped, year_2028(true));
    let lost = start(&mut with_2027(&dropped, &year_2027(true, false)).0).unwrap_err();
    assert!(
        lost.contains("a conta Conta termina 2027 com R$ 6.400,00"),
        "{lost}"
    );
}
