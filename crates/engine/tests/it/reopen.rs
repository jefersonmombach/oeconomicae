//! Reopening an operating year to adjust its configuration, and resuming it
//! (`docs/sheets/gemini.md` §5, 2026-12-05).

use oeconomicae_engine::{EngineError, Value};
use oeconomicae_model::ModelError;
use oeconomicae_storage::HttpRequest;
use serde_json::json;

use crate::support::{
    CHECKING, FakeTransport, PRINCIPAL, YEAR_2027, with_year, with_year_as, year_2027,
};

const RESERVE: &str = "00000000-0000-0000-0000-000000000011";

fn sent(transport: &FakeTransport) -> Vec<HttpRequest> {
    transport.sent.lock().unwrap().clone()
}

fn body(request: &HttpRequest) -> Value {
    serde_json::from_slice(request.body.as_deref().unwrap()).unwrap()
}

/// Year 2027 in `state` with one Principal entry (so the checking account and Principal are in
/// use) and a second checking account nothing uses.
fn year_with_an_entry(state: &str) -> String {
    let mut year: Value = serde_json::from_str(&year_2027(state, true)).unwrap();
    let row = &mut year[0];
    row["money_accounts"].as_array_mut().unwrap().push(json!({
        "id": RESERVE, "name": "Reserva", "kind": "checking", "closing_day": null,
        "due_day": null, "paid_from_account_id": null, "opening_balance": "500.00",
    }));
    row["entries"] = json!([{
        "id": "00000000-0000-0000-0000-000000000099",
        "cycle_id": "00000000-0000-0000-0000-000000000002", "section_id": PRINCIPAL,
        "date": "2027-01-05", "description": "Luz", "flow": "out", "planned": "200.00",
        "settled_amount": null, "settled_at": null, "statement_id": null,
        "installment_plan_id": null, "installment_number": null, "installment_count": null,
    }]);
    year.to_string()
}

#[test]
fn the_owner_reopens_an_operating_year_of_this_calendar_year() {
    let (mut session, transport) = with_year("operating", &year_with_an_entry("operating"));
    session.dispatch("year.reopen", &json!({})).unwrap();
    let request = &sent(&transport)[0];
    assert!(request.url.ends_with("/rest/v1/rpc/reopen_fiscal_year"));
    assert_eq!(body(request), json!({"p_year": YEAR_2027}));

    // A member cannot, and neither can a year still configuring.
    let (mut session, transport) =
        with_year_as("member", "operating", &year_with_an_entry("operating"));
    assert!(matches!(
        session.dispatch("year.reopen", &json!({})),
        Err(EngineError::CommandDisabled { .. })
    ));
    let (mut configuring, _) = with_year("configuring", &year_2027("configuring", true));
    assert!(matches!(
        configuring.dispatch("year.reopen", &json!({})),
        Err(EngineError::CommandDisabled { .. })
    ));
    assert!(sent(&transport).is_empty());
}

#[test]
fn a_reopened_year_records_nothing_and_resumes_with_its_own_function() {
    let (mut session, transport) = with_year("reopened", &year_with_an_entry("reopened"));
    assert!(matches!(
        session.dispatch(
            "entry.add",
            &json!({"section": PRINCIPAL, "cycle": 0, "date": "2027-01-06", "description": "Água",
                    "flow": "out", "planned": "90.00"}),
        ),
        Err(EngineError::CommandDisabled { .. })
    ));
    // Starting again would carry the previous year twice: it resumes instead.
    assert!(matches!(
        session.dispatch("year.start", &json!({})),
        Err(EngineError::CommandDisabled { .. })
    ));
    assert!(sent(&transport).is_empty());
    session.dispatch("year.resume", &json!({})).unwrap();
    let request = &sent(&transport)[0];
    assert!(request.url.ends_with("/rest/v1/rpc/resume_fiscal_year"));
    assert_eq!(body(request), json!({"p_year": YEAR_2027}));
}

#[test]
fn a_reopened_years_open_cycles_change_their_dates_and_keep_their_ids() {
    let (mut session, transport) = with_year("reopened", &year_with_an_entry("reopened"));
    session
        .dispatch(
            "year.setCycles",
            &json!({"cycles": [
                {"start": "2026-12-24", "end": "2027-01-25"},
                {"start": "2027-01-26", "end": "2027-02-24"},
                {"start": "2027-02-25", "end": "2027-03-26"},
            ]}),
        )
        .unwrap();
    let request = &sent(&transport)[0];
    assert!(request.url.ends_with("/rest/v1/rpc/set_fiscal_year_cycles"));
    let cycles = &body(request)["p_cycles"];
    assert_eq!(cycles[0]["id"], "00000000-0000-0000-0000-000000000002");
    assert_eq!(cycles[0]["end_date"], "2027-01-25");
    assert_eq!(cycles[1]["id"], "00000000-0000-0000-0000-000000000003");
    assert_eq!(cycles[1]["start_date"], "2027-01-26");
    assert_eq!(cycles[2]["start_date"], "2027-02-25");
    assert_ne!(cycles[2]["id"], cycles[1]["id"]);
}

#[test]
fn a_closed_cycle_keeps_its_dates_while_the_year_is_reopened() {
    let mut year: Value = serde_json::from_str(&year_with_an_entry("reopened")).unwrap();
    year[0]["cycles"][0]["closed_at"] = json!("2027-01-28T10:00:00Z");
    let (mut session, transport) = with_year("reopened", &year.to_string());
    assert_eq!(
        session.dispatch(
            "year.setCycles",
            &json!({"cycles": [
                {"start": "2026-12-24", "end": "2027-01-25"},
                {"start": "2027-01-26", "end": "2027-02-24"},
            ]}),
        ),
        Err(EngineError::InvalidParams(
            "o ciclo 1 está fechado; suas datas não mudam".to_string()
        ))
    );
    assert!(sent(&transport).is_empty());
    // The open one after it still moves its end.
    session
        .dispatch(
            "year.setCycles",
            &json!({"cycles": [
                {"start": "2026-12-24", "end": "2027-01-27"},
                {"start": "2027-01-28", "end": "2027-02-26"},
            ]}),
        )
        .unwrap();
}

/// The checking account in use, its opening balance typed as `opening`.
fn checking_opening(opening: &str) -> Value {
    json!({"id": CHECKING, "name": "Conta", "kind": "checking", "openingBalance": opening})
}

#[test]
fn an_account_in_use_corrects_its_opening_balance_until_the_first_cycle_closes() {
    // First cycle open: the typed opening balance changes (2026-12-10).
    let (mut session, transport) = with_year("reopened", &year_with_an_entry("reopened"));
    session
        .dispatch("account.save", &checking_opening("1.00"))
        .unwrap();
    assert_eq!(body(&sent(&transport)[0])["opening_balance"], "1.00");

    // First cycle closed: its close checked the balance against the bank.
    let mut year: Value = serde_json::from_str(&year_with_an_entry("reopened")).unwrap();
    year[0]["cycles"][0]["closed_at"] = json!("2027-01-28T09:00:00+00:00");
    let (mut session, transport) = with_year("reopened", &year.to_string());
    assert_eq!(
        session.dispatch("account.save", &checking_opening("1.00")),
        Err(EngineError::Model(ModelError::AccountInUse(
            oeconomicae_model::AccountId::new(CHECKING.parse().unwrap())
        )))
    );
    assert!(sent(&transport).is_empty());

    // Copied from the previous year: it opens with that year's closing, not a typed value.
    let mut year: Value = serde_json::from_str(&year_with_an_entry("reopened")).unwrap();
    year[0]["money_accounts"][0]["copied_from"] = json!("00000000-0000-0000-0000-000000000077");
    let (mut session, transport) = with_year("reopened", &year.to_string());
    assert_eq!(
        session.dispatch("account.save", &checking_opening("1.00")),
        Err(EngineError::Model(ModelError::AccountInUse(
            oeconomicae_model::AccountId::new(CHECKING.parse().unwrap())
        )))
    );
    assert!(sent(&transport).is_empty());
}

#[test]
fn what_the_records_use_keeps_its_behaviour_while_reopened() {
    let (mut session, transport) = with_year("reopened", &year_with_an_entry("reopened"));
    let principal = |budget: Value, name: &str| {
        json!({"id": PRINCIPAL, "name": name, "order": 3, "display": "subsheet",
               "direction": "both", "means": CHECKING, "settlement": "onExecute",
               "budget": budget, "installmentsAllowed": false})
    };
    for (id, params, error) in [
        (
            "section.save",
            principal(json!("100.00"), "Principal"),
            ModelError::SectionInUse(oeconomicae_model::SectionId::new(
                PRINCIPAL.parse().unwrap(),
            )),
        ),
        (
            "section.remove",
            json!({"id": PRINCIPAL}),
            ModelError::SectionInUse(oeconomicae_model::SectionId::new(
                PRINCIPAL.parse().unwrap(),
            )),
        ),
        (
            "year.setCycles",
            json!({"cycles": [{"start": "2026-12-24", "end": "2027-02-24"}]}),
            ModelError::CyclesFrozen,
        ),
    ] {
        assert_eq!(
            session.dispatch(id, &params),
            Err(EngineError::Model(error)),
            "{id}"
        );
    }
    assert!(sent(&transport).is_empty());

    // Its name, order and display change; so does whatever nothing uses yet.
    session
        .dispatch("section.save", &principal(Value::Null, "Contas"))
        .unwrap();
    let (mut session, transport) = with_year("reopened", &year_with_an_entry("reopened"));
    session
        .dispatch(
            "account.save",
            &json!({"id": RESERVE, "name": "Reserva", "kind": "checking", "openingBalance": "900.00"}),
        )
        .unwrap();
    assert_eq!(body(&sent(&transport)[0])["opening_balance"], "900.00");
    let (mut session, transport) = with_year("reopened", &year_with_an_entry("reopened"));
    session
        .dispatch(
            "year.setCycles",
            &json!({"cycles": [{"start": "2026-12-24", "end": "2027-01-27"},
                               {"start": "2027-01-28", "end": "2027-02-24"},
                               {"start": "2027-02-25", "end": "2027-03-24"}]}),
        )
        .unwrap();
    assert!(
        sent(&transport)[0]
            .url
            .ends_with("/rpc/set_fiscal_year_cycles")
    );
}
