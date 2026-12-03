//! Loading the fiscal year from Supabase after sign-in.

use std::sync::Arc;

use oeconomicae_engine::{Session, SessionEvent, Value};
use serde_json::json;

use crate::support::{FakeTransport, configured, session_json};

const HOUSEHOLD: &str = "00000000-0000-0000-0000-000000000009";

fn year_id(label: i32) -> String {
    format!("00000000-0000-0000-0000-00000000{label:04}")
}

/// A listed year; `cycles` are (start, end) pairs.
fn listed(label: i32, household: &str, cycles: &[(&str, &str)]) -> serde_json::Value {
    json!({
        "id": year_id(label),
        "household_id": household,
        "label": label,
        "state": "operating",
        "cycles": cycles.iter().map(|(s, e)| json!({"start_date": s, "end_date": e})).collect::<Vec<_>>(),
    })
}

/// Fiscal year 2027 (24-Dez-2026 to 24-Feb-2027) with one checking account and one section.
fn year_2027() -> String {
    let account = "00000000-0000-0000-0000-000000000010";
    json!([{
        "id": year_id(2027),
        "household_id": HOUSEHOLD,
        "label": 2027,
        "state": "operating",
        "cycles": [
            {"id": "00000000-0000-0000-0000-000000000002", "start_date": "2026-12-24", "end_date": "2027-01-27"},
            {"id": "00000000-0000-0000-0000-000000000003", "start_date": "2027-01-28", "end_date": "2027-02-24"},
        ],
        "money_accounts": [{
            "id": account, "name": "Conta", "kind": "checking", "closing_day": null,
            "due_day": null, "paid_from_account_id": null, "opening_balance": "1500.00",
        }],
        "sections": [{
            "id": "00000000-0000-0000-0000-000000000020", "name": "Principal", "position": 0,
            "display": "principal_rows", "direction": "both", "means_account_id": account,
            "settlement": "on_execute", "budget": null, "installments_allowed": false,
        }],
        "recurring_templates": [], "budgets": [], "statements": [], "installment_plans": [],
        "entries": [], "transfers": [], "adjustments": [],
    }])
    .to_string()
}

fn urls(transport: &FakeTransport) -> Vec<String> {
    transport
        .sent
        .lock()
        .unwrap()
        .iter()
        .map(|r| r.url.clone())
        .collect()
}

/// Signed in (today is 2027-01-10) with the year list request on its way.
fn signed_in_listing() -> (Session, Arc<FakeTransport>) {
    let transport = FakeTransport::holding();
    let mut session = configured(transport.clone());
    session
        .dispatch(
            "auth.signIn",
            &json!({"email": "ana@example.test", "password": "segredo"}),
        )
        .unwrap();
    transport.answer(200, &session_json("tok", "ref"));
    assert_eq!(session.poll(), vec![SessionEvent::SignedIn]);
    assert!(session.overview().loading_year);
    assert!(session.is_busy());
    let households = urls(&transport).pop().unwrap();
    assert!(
        households.contains("/rest/v1/households?select=id"),
        "{households}"
    );
    transport.answer(200, &json!([{"id": HOUSEHOLD}]).to_string());
    assert_eq!(session.poll(), vec![]);
    assert!(session.overview().has_household);
    let list = urls(&transport).pop().unwrap();
    assert!(list.contains("/rest/v1/fiscal_years?select="), "{list}");
    (session, transport)
}

#[test]
fn signing_in_loads_the_year_that_holds_today() {
    let (mut session, transport) = signed_in_listing();
    let years = json!([
        listed(2028, HOUSEHOLD, &[]),
        listed(
            2027,
            HOUSEHOLD,
            &[("2027-01-28", "2027-02-24"), ("2026-12-24", "2027-01-27")]
        ),
        listed(2026, HOUSEHOLD, &[("2025-12-24", "2026-12-23")]),
    ]);
    transport.answer(200, &years.to_string());
    assert_eq!(session.poll(), vec![]);
    let load = urls(&transport).pop().unwrap();
    assert!(
        load.ends_with(&format!("id=eq.{}", year_id(2027))),
        "{load}"
    );

    transport.answer(200, &year_2027());
    assert_eq!(session.poll(), vec![SessionEvent::YearLoaded(2027)]);
    let overview = session.overview();
    assert_eq!(overview.fiscal_year, Some(2027));
    assert!(overview.current_cycle.is_some());
    assert_eq!(overview.account_count, 1);
    assert!(!overview.loading_year);
    assert!(!session.is_busy());
}

#[test]
fn without_a_year_holding_today_the_latest_is_loaded() {
    let (mut session, transport) = signed_in_listing();
    let years = json!([
        listed(2025, HOUSEHOLD, &[("2024-12-24", "2025-12-23")]),
        listed(2026, HOUSEHOLD, &[("2025-12-24", "2026-12-23")]),
    ]);
    transport.answer(200, &years.to_string());
    session.poll();
    assert!(urls(&transport).pop().unwrap().ends_with(&year_id(2026)));
}

#[test]
fn a_household_without_a_year_with_cycles_has_nothing_to_load() {
    let (mut session, transport) = signed_in_listing();
    transport.answer(200, &json!([listed(2027, HOUSEHOLD, &[])]).to_string());
    assert_eq!(session.poll(), vec![SessionEvent::NoFiscalYear]);
    assert_eq!(urls(&transport).len(), 3);
    assert!(!session.is_busy());
    assert_eq!(session.overview().fiscal_year, None);
}

#[test]
fn years_of_two_households_are_not_supported_yet() {
    let (mut session, transport) = signed_in_listing();
    let years = json!([
        listed(2027, HOUSEHOLD, &[("2026-12-24", "2027-01-27")]),
        listed(
            2026,
            "00000000-0000-0000-0000-0000000000aa",
            &[("2025-12-24", "2026-12-23")]
        ),
    ]);
    transport.answer(200, &years.to_string());
    let events = session.poll();
    assert!(
        matches!(events.as_slice(), [SessionEvent::YearLoadFailed(msg)] if msg.contains("família")),
        "{events:?}"
    );
    assert_eq!(urls(&transport).len(), 3);
}

#[test]
fn a_failed_load_is_reported_and_leaves_no_year() {
    let (mut session, transport) = signed_in_listing();
    transport.answer(
        200,
        &json!([listed(2027, HOUSEHOLD, &[("2026-12-24", "2027-01-27")])]).to_string(),
    );
    session.poll();
    transport.answer(200, r#"[{"id": "not-a-year"}]"#);
    assert!(matches!(
        session.poll().as_slice(),
        [SessionEvent::YearLoadFailed(_)]
    ));
    assert_eq!(session.overview().fiscal_year, None);
    assert!(!session.is_busy());
}

#[test]
fn signing_out_drops_the_year_and_any_load_still_on_its_way() {
    let (mut session, transport) = signed_in_listing();
    transport.answer(
        200,
        &json!([listed(2027, HOUSEHOLD, &[("2026-12-24", "2027-01-27")])]).to_string(),
    );
    session.poll();
    // The year arrives after the user signed out.
    session.dispatch("auth.signOut", &Value::Null).unwrap();
    transport.answer(200, &year_2027());
    assert_eq!(session.poll(), vec![]);
    assert_eq!(session.overview().fiscal_year, None);
    assert!(!session.is_busy());
}

#[test]
fn signing_out_drops_a_loaded_year() {
    let (mut session, transport) = signed_in_listing();
    transport.answer(
        200,
        &json!([listed(
            2027,
            HOUSEHOLD,
            &[("2026-12-24", "2027-01-27"), ("2027-01-28", "2027-02-24")]
        )])
        .to_string(),
    );
    session.poll();
    transport.answer(200, &year_2027());
    session.poll();
    assert_eq!(session.overview().fiscal_year, Some(2027));
    session.dispatch("auth.signOut", &Value::Null).unwrap();
    assert_eq!(session.overview().fiscal_year, None);
    assert_eq!(session.overview().account_count, 0);
}
