//! The checks of the services the app depends on (`health.check`).

use oeconomicae_engine::{Condition, EngineError, Service, Session, Value};
use serde_json::json;

use crate::support::{
    FakeTransport, ManualClock, PROJECT_URL, configured, configured_at, empty, operating,
    session_json, with_year, year_2027,
};

const SITE: &str = "https://site.test/app/";

fn check(session: &mut Session) {
    session.dispatch("health.check", &Value::Null).unwrap();
}

#[test]
fn a_check_asks_the_site_auth_and_the_database() {
    let (mut session, transport) = with_year("operating", &year_2027("operating", true));
    session.set_site(transport.clone(), SITE.to_string());
    check(&mut session);
    {
        let sent = transport.sent.lock().unwrap();
        let urls: Vec<&str> = sent.iter().map(|r| r.url.as_str()).collect();
        assert_eq!(urls.len(), 3);
        assert!(urls[0].starts_with(&format!("{SITE}?")));
        assert_eq!(urls[1], format!("{PROJECT_URL}/auth/v1/health"));
        assert_eq!(
            urls[2],
            format!("{PROJECT_URL}/rest/v1/households?select=id&limit=1")
        );
        // The site is another server: it gets neither the key nor the token.
        assert!(sent[0].headers.is_empty());
    }
    // One round at a time, and nobody is made to wait for it.
    assert!(matches!(
        session.dispatch("health.check", &Value::Null),
        Err(EngineError::CommandDisabled { .. })
    ));
    assert!(session.is_busy());
    assert_eq!(session.waiting(), None);

    transport.answer(200, "[]");
    assert_eq!(session.poll(), vec![]);
    assert!(!session.is_busy());
    for service in Service::ALL {
        assert_eq!(
            session.service_health(service).condition(),
            Condition::Good,
            "{service:?}"
        );
    }
}

#[test]
fn a_check_times_the_answer_when_it_arrives() {
    let clock = ManualClock::at(1_000);
    let transport = FakeTransport::holding();
    let mut session = configured_at(transport.clone(), clock.clone());
    let auth = |session: &Session| session.service_health(Service::Auth).clone();

    for seconds in [1, 5] {
        check(&mut session);
        clock.advance(seconds);
        transport.answer(200, "{}");
        // The UI may read it much later (a tab in the background).
        clock.advance(600);
        session.poll();
    }
    assert_eq!(auth(&session).last().unwrap().millis, 5_000);
    assert_eq!(auth(&session).condition(), Condition::Slow);
    assert_eq!(auth(&session).average_millis(), Some(3_000));
    assert_eq!(auth(&session).slowest_millis(), Some(5_000));

    // A failure counts against availability, not in the times.
    check(&mut session);
    clock.advance(30);
    transport.answer(503, "");
    session.poll();
    let health = auth(&session);
    assert_eq!(health.condition(), Condition::Failing);
    assert_eq!(health.last().unwrap().failure.as_deref(), Some("HTTP 503"));
    assert_eq!((health.answered(), health.checks().len()), (2, 3));
    assert_eq!(health.average_millis(), Some(3_000));
}

#[test]
fn only_the_last_hour_of_checks_is_kept() {
    let mut session = configured(FakeTransport::replying(200, "{}"));
    for _ in 0..70 {
        check(&mut session);
        session.poll();
    }
    assert_eq!(session.service_health(Service::Auth).checks().len(), 60);
}

#[test]
fn the_database_is_checked_only_when_signed_in() {
    let transport = FakeTransport::holding();
    let mut session = configured(transport.clone());
    assert!(session.unchecked_reason(Service::Database).is_some());
    check(&mut session);
    assert_eq!(transport.sent.lock().unwrap().len(), 1);
    assert_eq!(operating().unchecked_reason(Service::Database), None);
}

#[test]
fn checks_are_due_every_minute_and_at_once_for_a_service_never_checked() {
    let clock = ManualClock::at(1_000);
    let transport = FakeTransport::holding();
    let mut session = configured_at(transport.clone(), clock.clone());
    assert_eq!(session.seconds_until_health_check(), 0);
    check(&mut session);
    transport.answer(200, "{}");
    session.poll();
    clock.advance(20);
    assert_eq!(session.seconds_until_health_check(), 40);
    clock.advance(-500);
    assert_eq!(session.seconds_until_health_check(), 60);

    // Signing in brings the database, not checked yet.
    session
        .dispatch(
            "auth.signIn",
            &json!({"email": "ana@example.test", "password": "segredo"}),
        )
        .unwrap();
    transport.answer(200, &session_json("tok", "ref"));
    session.poll();
    assert_eq!(session.seconds_until_health_check(), 0);
}

#[test]
fn a_check_waits_for_the_token_to_be_renewed() {
    let clock = ManualClock::at(1_000);
    let transport = FakeTransport::holding();
    let mut session = configured_at(transport.clone(), clock.clone());
    session
        .dispatch(
            "auth.signIn",
            &json!({"email": "ana@example.test", "password": "segredo"}),
        )
        .unwrap();
    transport.answer(200, &session_json("tok", "ref"));
    session.poll();
    clock.advance(7_200);
    session.poll();
    assert!(session.check_enabled("health.check").is_err());
}

#[test]
fn with_no_server_there_is_nothing_to_check() {
    let mut session = empty();
    assert!(matches!(
        session.dispatch("health.check", &Value::Null),
        Err(EngineError::CommandDisabled { .. })
    ));
    // Bad params send nothing.
    let transport = FakeTransport::holding();
    let mut session = configured(transport.clone());
    assert!(session.dispatch("health.check", &json!({"a": 1})).is_err());
    assert!(transport.sent.lock().unwrap().is_empty());
    assert!(!session.is_busy());
}
