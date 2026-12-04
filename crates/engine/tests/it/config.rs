//! Configuring a fiscal year: every change is checked by the model before it is written, goes
//! out as one request, and the year is reloaded after it.

use oeconomicae_engine::{EngineError, SessionEvent, Value};
use oeconomicae_storage::{HttpRequest, Method};
use serde_json::json;

use crate::support::{
    CHECKING, FakeTransport, HOUSEHOLD, PRINCIPAL, YEAR_2027, configured, session_json, with_year,
    year_2027, years_list,
};

fn sent(transport: &FakeTransport) -> Vec<HttpRequest> {
    transport.sent.lock().unwrap().clone()
}

fn body(request: &HttpRequest) -> Value {
    serde_json::from_slice(request.body.as_deref().unwrap()).unwrap()
}

fn configuring_year(
    with_section: bool,
) -> (oeconomicae_engine::Session, std::sync::Arc<FakeTransport>) {
    with_year("configuring", &year_2027("configuring", with_section))
}

fn refused(result: Result<Value, EngineError>) -> bool {
    matches!(
        result,
        Err(EngineError::InvalidParams(_) | EngineError::Model(_))
    )
}

#[test]
fn a_new_account_is_checked_written_and_the_year_reloaded() {
    let (mut session, transport) = configuring_year(true);
    let result = session
        .dispatch(
            "account.save",
            &json!({"name": "Cartão", "kind": "card", "closingDay": 3, "dueDay": 10,
                    "paidFrom": CHECKING, "openingBalance": "0.00"}),
        )
        .unwrap();
    assert!(session.overview().saving);
    let requests = sent(&transport);
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].method, Method::Post);
    assert!(requests[0].url.ends_with("/rest/v1/money_accounts"));
    let row = body(&requests[0]);
    assert_eq!(row["id"], result["id"]);
    assert_eq!(row["fiscal_year_id"], YEAR_2027);
    assert_eq!(row["household_id"], HOUSEHOLD);
    assert_eq!(row["paid_from_account_id"], CHECKING);
    assert_eq!(row["opening_balance"], "0.00");

    transport.answer(201, &json!([row]).to_string());
    assert_eq!(session.poll(), vec![SessionEvent::Saved]);
    assert!(!session.overview().saving);
    // The year list is read again, then the same year.
    let list = sent(&transport).pop().unwrap();
    assert!(list.url.contains("order=label.desc"), "{}", list.url);
    transport.answer(200, &years_list("configuring"));
    session.poll();
    let reload = sent(&transport).pop().unwrap();
    assert!(
        reload.url.ends_with(&format!("id=eq.{YEAR_2027}")),
        "{}",
        reload.url
    );
}

#[test]
fn an_existing_account_is_updated_in_place() {
    let (mut session, transport) = configuring_year(true);
    session
        .dispatch(
            "account.save",
            &json!({"id": CHECKING, "name": "Conta corrente", "kind": "checking",
                    "openingBalance": "1234.56"}),
        )
        .unwrap();
    let request = &sent(&transport)[0];
    assert_eq!(request.method, Method::Patch);
    assert!(
        request
            .url
            .ends_with(&format!("money_accounts?id=eq.{CHECKING}"))
    );
    let row = body(request);
    assert_eq!(row["name"], "Conta corrente");
    assert_eq!(row["opening_balance"], "1234.56");
    assert!(row.get("id").is_none() && row.get("household_id").is_none());

    // The row was gone: nothing changed on the server.
    transport.answer(200, "[]");
    assert!(matches!(
        session.poll().as_slice(),
        [SessionEvent::SaveFailed(_)]
    ));
}

#[test]
fn changes_the_model_refuses_never_reach_the_network() {
    let (mut session, transport) = configuring_year(true);
    let other = "00000000-0000-0000-0000-0000000000ff";
    for (id, params) in [
        // A card needs its days and paying account; a checking account has none.
        (
            "account.save",
            json!({"name": "Cartão", "kind": "card", "openingBalance": "0"}),
        ),
        (
            "account.save",
            json!({"name": "Conta", "kind": "checking", "dueDay": 5, "openingBalance": "0"}),
        ),
        // Paid from an account that does not exist.
        (
            "account.save",
            json!({"name": "Cartão", "kind": "card", "closingDay": 3, "dueDay": 10,
                                "paidFrom": other, "openingBalance": "0"}),
        ),
        (
            "account.save",
            json!({"name": "Conta", "kind": "checking", "openingBalance": "12,50"}),
        ),
        (
            "account.save",
            json!({"id": other, "name": "Conta", "kind": "checking", "openingBalance": "1"}),
        ),
        // The Principal section still uses the account.
        ("account.remove", json!({"id": CHECKING})),
        // Settling on statement payment needs a card.
        (
            "section.save",
            json!({"name": "Crédito", "order": 1, "display": "subsheet",
                                "direction": "out", "means": CHECKING,
                                "settlement": "onStatementPayment", "installmentsAllowed": false}),
        ),
        (
            "section.save",
            json!({"name": "Débito", "order": 1, "display": "subsheet",
                                "direction": "out", "means": CHECKING, "settlement": "immediate",
                                "budget": "-1.00", "installmentsAllowed": false}),
        ),
        // A template needs a description.
        (
            "template.save",
            json!({"section": PRINCIPAL, "description": "", "flow": "out",
                                 "estimated": "10.00"}),
        ),
        ("template.remove", json!({"id": other})),
        ("section.remove", json!({"id": other})),
        // Cycles with a gap, or overlapping the 2026 year.
        (
            "year.setCycles",
            json!({"cycles": [{"start": "2026-12-24", "end": "2027-01-10"},
                                             {"start": "2027-01-12", "end": "2027-02-24"}]}),
        ),
        (
            "year.setCycles",
            json!({"cycles": [{"start": "2026-12-01", "end": "2027-02-24"}]}),
        ),
    ] {
        assert!(refused(session.dispatch(id, &params)), "{id} {params}");
    }
    assert!(sent(&transport).is_empty());
    assert!(!session.is_busy());
}

#[test]
fn a_section_and_a_template_are_written_with_their_attributes() {
    let (mut session, transport) = configuring_year(true);
    session
        .dispatch(
            "section.save",
            &json!({"name": "Combustível", "order": 4, "display": "subsheet", "direction": "out",
                    "means": CHECKING, "settlement": "immediate", "budget": "600.00",
                    "installmentsAllowed": false}),
        )
        .unwrap();
    let row = body(&sent(&transport)[0]);
    assert_eq!(row["display"], "subsheet");
    assert_eq!(row["settlement"], "immediate");
    assert_eq!(row["budget"], "600.00");
    assert_eq!(row["position"], 4);
    transport.answer(201, "[{}]");
    session.poll();
    transport.answer(200, &years_list("configuring"));
    session.poll();
    transport.answer(200, &year_2027("configuring", true));
    session.poll();

    session
        .dispatch(
            "template.save",
            &json!({"section": PRINCIPAL, "description": "Salário", "flow": "in",
                    "estimated": "5000.00"}),
        )
        .unwrap();
    let row = body(sent(&transport).last().unwrap());
    assert_eq!(row["section_id"], PRINCIPAL);
    assert_eq!(row["flow"], "in");
    assert_eq!(row["estimated"], "5000.00");
}

#[test]
fn a_year_starts_only_when_its_configuration_is_complete() {
    let (mut session, transport) = configuring_year(false);
    assert!(matches!(
        session.dispatch("year.start", &json!({})),
        Err(EngineError::Model(
            oeconomicae_model::ModelError::NoSections
        ))
    ));
    assert!(sent(&transport).is_empty());

    let (mut session, transport) = configuring_year(true);
    session.dispatch("year.start", &json!({})).unwrap();
    let request = &sent(&transport)[0];
    assert!(request.url.ends_with("/rest/v1/rpc/start_fiscal_year"));
    // A year not copied from another receives nothing from it.
    assert_eq!(
        body(request),
        json!({"p_year": YEAR_2027, "p_plans": [], "p_parcels": []})
    );
}

#[test]
fn an_operating_years_configuration_is_frozen() {
    let (mut session, transport) = with_year("operating", &year_2027("operating", true));
    for (id, params) in [
        (
            "account.save",
            json!({"name": "Nova", "kind": "checking", "openingBalance": "0"}),
        ),
        ("section.remove", json!({"id": PRINCIPAL})),
        ("year.start", json!({})),
        (
            "year.setCycles",
            json!({"cycles": [{"start": "2026-12-24", "end": "2027-02-24"}]}),
        ),
    ] {
        assert!(
            matches!(
                session.dispatch(id, &params),
                Err(EngineError::CommandDisabled { .. })
            ),
            "{id}"
        );
    }
    assert!(sent(&transport).is_empty());
}

#[test]
fn new_cycles_replace_the_old_ones_with_new_ids() {
    let (mut session, transport) = configuring_year(true);
    session
        .dispatch(
            "year.setCycles",
            &json!({"cycles": [{"start": "2026-12-24", "end": "2027-01-23"},
                               {"start": "2027-01-24", "end": "2027-02-24"}]}),
        )
        .unwrap();
    let request = &sent(&transport)[0];
    assert!(request.url.ends_with("/rest/v1/rpc/set_fiscal_year_cycles"));
    let args = body(request);
    assert_eq!(args["p_year"], YEAR_2027);
    assert_eq!(args["p_cycles"][1]["start_date"], "2027-01-24");
    assert_ne!(args["p_cycles"][0]["id"], args["p_cycles"][1]["id"]);
}

#[test]
fn the_next_year_is_a_copy_that_starts_the_day_after() {
    let (mut session, transport) = with_year("operating", &year_2027("operating", true));
    // A gap after 24-Feb, a label that is not later, a label already taken.
    for params in [
        json!({"label": 2028, "cycles": [{"start": "2027-03-01", "end": "2027-03-31"}]}),
        json!({"label": 2027, "cycles": [{"start": "2027-02-25", "end": "2027-03-31"}]}),
        json!({"label": 9999999, "cycles": [{"start": "2027-02-25", "end": "2027-03-31"}]}),
    ] {
        assert!(
            refused(session.dispatch("year.copyToNext", &params)),
            "{params}"
        );
    }
    assert!(sent(&transport).is_empty());

    let result = session
        .dispatch(
            "year.copyToNext",
            &json!({"label": 2028, "cycles": [{"start": "2027-02-25", "end": "2027-03-31"}]}),
        )
        .unwrap();
    let args = body(&sent(&transport)[0]);
    assert_eq!(args["p_from"], YEAR_2027);
    assert_eq!(args["p_year"], result["id"]);
    assert_eq!(args["p_label"], 2028);
    // Once copied, the new year is the one loaded, though 2027 holds today.
    transport.answer(200, "");
    assert_eq!(session.poll(), vec![SessionEvent::Saved]);
    let mut years: Value = serde_json::from_str(&years_list("operating")).unwrap();
    years.as_array_mut().unwrap().insert(
        0,
        json!({"id": result["id"], "household_id": HOUSEHOLD, "label": 2028,
               "state": "configuring",
               "cycles": [{"start_date": "2027-02-25", "end_date": "2027-03-31"}]}),
    );
    transport.answer(200, &years.to_string());
    session.poll();
    let reload = sent(&transport).pop().unwrap();
    assert!(
        reload
            .url
            .ends_with(&format!("id=eq.{}", result["id"].as_str().unwrap()))
    );
}

#[test]
fn a_new_user_creates_the_household_then_the_first_year() {
    let transport = FakeTransport::holding();
    let mut session = configured(transport.clone());
    session
        .dispatch(
            "auth.signIn",
            &json!({"email": "ana@example.test", "password": "x"}),
        )
        .unwrap();
    transport.answer(200, &session_json("tok", "ref"));
    session.poll();
    transport.answer(200, "[]");
    session.poll();
    transport.answer(200, "[]");
    assert_eq!(session.poll(), vec![SessionEvent::NoHousehold]);
    assert!(matches!(
        session.dispatch("year.create", &json!({"label": 2027, "cycles": []})),
        Err(EngineError::CommandDisabled { .. })
    ));

    session
        .dispatch("household.create", &json!({"name": "Casa"}))
        .unwrap();
    let request = sent(&transport).pop().unwrap();
    assert!(request.url.ends_with("/rest/v1/rpc/create_household"));
    transport.answer(200, &json!(HOUSEHOLD).to_string());
    assert_eq!(session.poll(), vec![SessionEvent::Saved]);
    // The household list is read again, and this time there is one.
    transport.answer(200, &crate::support::households("owner"));
    session.poll();
    transport.answer(200, "[]");
    assert_eq!(session.poll(), vec![SessionEvent::NoFiscalYear]);
    assert!(session.overview().has_household);

    let result = session
        .dispatch(
            "year.create",
            &json!({"label": 2027, "cycles": [{"start": "2026-12-24", "end": "2027-01-27"},
                                              {"start": "2027-01-28", "end": "2027-02-24"}]}),
        )
        .unwrap();
    let args = body(&sent(&transport).pop().unwrap());
    assert_eq!(args["p_household"], HOUSEHOLD);
    assert_eq!(args["p_year"], result["id"]);
    assert_eq!(args["p_cycles"].as_array().unwrap().len(), 2);

    // The new year joins the year list, so the next create sees its label and days.
    transport.answer(200, "");
    assert_eq!(session.poll(), vec![SessionEvent::Saved]);
    transport.answer(
        200,
        &json!([{"id": result["id"], "household_id": HOUSEHOLD, "label": 2027,
                 "state": "configuring",
                 "cycles": [{"start_date": "2026-12-24", "end_date": "2027-02-24"}]}])
        .to_string(),
    );
    session.poll();
    assert_eq!(session.years().len(), 1);
    transport.answer(
        200,
        &year_2027("configuring", false).replace(YEAR_2027, result["id"].as_str().unwrap()),
    );
    assert_eq!(session.poll(), vec![SessionEvent::YearLoaded(2027)]);
    assert!(refused(session.dispatch(
        "year.create",
        &json!({"label": 2027, "cycles": [{"start": "2027-03-01", "end": "2027-03-31"}]}),
    )));
}

#[test]
fn signing_out_drops_a_write_still_on_its_way() {
    let (mut session, transport) = configuring_year(true);
    session
        .dispatch(
            "account.save",
            &json!({"name": "Reserva", "kind": "checking", "openingBalance": "10.00"}),
        )
        .unwrap();
    session.dispatch("auth.signOut", &Value::Null).unwrap();
    transport.answer(201, "[{}]");
    assert_eq!(session.poll(), vec![]);
    assert!(!session.is_busy());
}

#[test]
fn errors_name_the_accounts_and_sections_they_are_about() {
    let (mut session, _) = configuring_year(true);
    let err = session
        .dispatch("account.remove", &json!({"id": CHECKING}))
        .unwrap_err();
    let message = session.explain(&err);
    assert!(message.contains("“Conta”"), "{message}");
    assert!(!message.contains(CHECKING), "{message}");
}
