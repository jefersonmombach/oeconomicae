//! Closing a fiscal year for good, once every cycle is closed.

use oeconomicae_engine::{EngineError, Session, Value};
use oeconomicae_model::YearState;
use oeconomicae_storage::HttpRequest;
use serde_json::json;

use crate::support::{
    FakeTransport, PRINCIPAL, YEAR_2027, with_year, with_year_as, year_2027, years_list,
};

fn sent(transport: &FakeTransport) -> Vec<HttpRequest> {
    transport.sent.lock().unwrap().clone()
}

/// Year 2027 in `state`, the first `closed` of its two cycles closed.
fn year(state: &str, closed: usize) -> String {
    let mut year: Value = serde_json::from_str(&year_2027(state, true)).unwrap();
    for cycle in year[0]["cycles"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .take(closed)
    {
        cycle["closed_at"] = json!("2027-02-25T09:00:00+00:00");
    }
    year.to_string()
}

/// Why `command` is refused.
fn refusal(session: &mut Session, command: &str) -> String {
    match session.dispatch(command, &json!({})) {
        Err(EngineError::CommandDisabled { reason, .. }) => reason,
        other => panic!("{command}: {other:?}"),
    }
}

#[test]
fn the_owner_closes_a_year_whose_cycles_are_all_closed() {
    let (mut session, transport) = with_year("operating", &year("operating", 2));
    session.dispatch("year.close", &json!({})).unwrap();
    let requests = sent(&transport);
    assert_eq!(requests.len(), 1);
    assert!(requests[0].url.ends_with("/rest/v1/rpc/close_fiscal_year"));
    let body: Value = serde_json::from_slice(requests[0].body.as_deref().unwrap()).unwrap();
    assert_eq!(body, json!({"p_year": YEAR_2027}));

    // The year is read again, closed.
    transport.answer(204, "");
    session.poll();
    transport.answer(200, &years_list("closed"));
    session.poll();
    transport.answer(200, &year("closed", 2));
    session.poll();
    assert_eq!(session.fiscal_year().unwrap().state(), YearState::Closed);
}

#[test]
fn a_year_with_an_open_cycle_does_not_close() {
    for (closed, reason) in [
        (
            0,
            "o exercício ainda tem 2 ciclos abertos; feche-os antes de encerrar",
        ),
        (
            1,
            "o exercício ainda tem 1 ciclo aberto; feche-o antes de encerrar",
        ),
    ] {
        let (mut session, transport) = with_year("operating", &year("operating", closed));
        assert_eq!(refusal(&mut session, "year.close"), reason);
        assert!(sent(&transport).is_empty());
    }
}

#[test]
fn only_the_owner_closes_and_only_an_operating_year() {
    let (mut member, transport) = with_year_as("member", "operating", &year("operating", 2));
    assert_eq!(
        refusal(&mut member, "year.close"),
        "só o dono da família pode fazer isso"
    );
    assert!(sent(&transport).is_empty());

    for (state, name) in [
        ("configuring", "em configuração"),
        ("reopened", "reaberto para ajustes"),
        ("closed", "encerrado"),
    ] {
        let (mut session, transport) = with_year(state, &year(state, 2));
        assert_eq!(
            refusal(&mut session, "year.close"),
            format!("não é possível encerrar o exercício com o exercício {name}")
        );
        assert!(sent(&transport).is_empty());
    }
}

#[test]
fn a_closed_year_only_hands_over_to_the_next() {
    let (mut session, transport) = with_year("closed", &year("closed", 2));
    for command in ["year.reopen", "year.start", "year.resume"] {
        refusal(&mut session, command);
    }
    assert!(matches!(
        session.dispatch(
            "entry.add",
            &json!({"section": PRINCIPAL, "cycle": 1, "date": "2027-02-06", "description": "Água",
                    "flow": "out", "planned": "90.00"}),
        ),
        Err(EngineError::CommandDisabled { .. })
    ));
    assert!(sent(&transport).is_empty());

    session
        .dispatch(
            "year.copyToNext",
            &json!({"label": 2028, "cycles": [{"start": "2027-02-25", "end": "2027-03-24"}]}),
        )
        .unwrap();
    assert!(sent(&transport)[0].url.ends_with("/rpc/copy_fiscal_year"));
}
