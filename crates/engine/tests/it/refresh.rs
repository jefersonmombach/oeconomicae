//! Keeping the sign-in: refresh before expiry, resume at startup, forget on sign-out.

use std::sync::Arc;

use oeconomicae_engine::{Session, SessionEvent, Value};
use serde_json::json;

use crate::support::{
    FakeTransport, ManualClock, MemoryStore, PROJECT_URL, configured_at, session_json,
};

const START: i64 = 1_800_000_000;

fn bearer(transport: &FakeTransport, index: usize) -> Option<String> {
    let sent = transport.sent.lock().unwrap();
    sent.get(index)?
        .headers
        .iter()
        .find(|(name, _)| name == "Authorization")
        .map(|(_, value)| value.clone())
}

fn last_url(transport: &FakeTransport) -> String {
    transport.sent.lock().unwrap().last().unwrap().url.clone()
}

fn sent_count(transport: &FakeTransport) -> usize {
    transport.sent.lock().unwrap().len()
}

/// Signed in with `tok-1`/`ref-1` at `START`, remembered in a memory store.
fn signed_in() -> (
    Session,
    Arc<FakeTransport>,
    Arc<ManualClock>,
    Arc<MemoryStore>,
) {
    let transport = FakeTransport::holding();
    let clock = ManualClock::at(START);
    let store = Arc::new(MemoryStore::default());
    let mut session = configured_at(transport.clone(), clock.clone());
    session.set_token_store(store.clone());
    session
        .dispatch(
            "auth.signIn",
            &json!({"email": "ana@example.test", "password": "segredo"}),
        )
        .unwrap();
    transport.answer(200, &session_json("tok-1", "ref-1"));
    assert_eq!(session.poll(), vec![SessionEvent::SignedIn]);
    // The user has no household yet; the household list is the second request, the
    // invitations waiting for them the third.
    transport.answer(200, "[]");
    assert_eq!(session.poll(), vec![]);
    transport.answer(200, "[]");
    assert_eq!(session.poll(), vec![SessionEvent::NoHousehold]);
    assert_eq!(sent_count(&transport), 3);
    (session, transport, clock, store)
}

fn saved(token: &str) -> String {
    json!({"url": PROJECT_URL, "refresh_token": token}).to_string()
}

#[test]
fn a_sign_in_is_saved_and_refreshed_a_minute_before_it_expires() {
    let (mut session, transport, clock, store) = signed_in();
    assert_eq!(store.saved_token().as_deref(), Some("ref-1"));
    assert_eq!(session.seconds_until_due(), Some(3540));

    clock.advance(3539);
    session.poll();
    assert_eq!(sent_count(&transport), 3);

    clock.advance(1);
    assert_eq!(session.poll(), vec![]);
    assert_eq!(sent_count(&transport), 4);
    assert!(last_url(&transport).ends_with("grant_type=refresh_token"));
    assert!(session.is_busy());
    // One refresh at a time.
    clock.advance(10);
    session.poll();
    assert_eq!(sent_count(&transport), 4);

    transport.answer(200, &session_json("tok-2", "ref-2"));
    assert_eq!(session.poll(), vec![]);
    assert!(session.overview().supabase_connected);
    assert!(!session.is_busy());
    // Auth rotates the refresh token; the new one is the one saved.
    assert_eq!(store.saved_token().as_deref(), Some("ref-2"));
    assert_eq!(session.seconds_until_due(), Some(3540));

    // The new access token is the one used from now on.
    session.dispatch("auth.signOut", &Value::Null).unwrap();
    assert_eq!(bearer(&transport, 4).as_deref(), Some("Bearer tok-2"));
}

#[test]
fn a_refused_refresh_signs_out_and_forgets_the_saved_sign_in() {
    let (mut session, transport, clock, store) = signed_in();
    clock.advance(3540);
    session.poll();
    transport.answer(
        400,
        r#"{"error":"invalid_grant","error_description":"Invalid Refresh Token: Already Used"}"#,
    );
    assert_eq!(
        session.poll(),
        vec![SessionEvent::SignedOut(
            "a sessão expirou; entre de novo".to_string()
        )]
    );
    assert!(!session.overview().supabase_connected);
    assert_eq!(*store.value.lock().unwrap(), None);
    assert_eq!(session.seconds_until_due(), None);
}

#[test]
fn a_refresh_that_fails_on_the_way_keeps_the_session_and_tries_again() {
    let (mut session, transport, clock, store) = signed_in();
    clock.advance(3540);
    session.poll();
    transport.answer(503, "upstream unavailable");
    assert_eq!(session.poll(), vec![]);
    assert!(session.overview().supabase_connected);
    assert_eq!(store.saved_token().as_deref(), Some("ref-1"));
    assert_eq!(session.seconds_until_due(), Some(30));

    clock.advance(30);
    session.poll();
    assert_eq!(sent_count(&transport), 5);
}

#[test]
fn a_saved_sign_in_resumes_at_startup() {
    let transport = FakeTransport::holding();
    let mut session = configured_at(transport.clone(), ManualClock::at(START));
    let store = MemoryStore::holding(&saved("ref-saved"));
    session.set_token_store(store.clone());

    assert!(session.overview().signing_in);
    let body: Value =
        serde_json::from_slice(transport.sent.lock().unwrap()[0].body.as_deref().unwrap()).unwrap();
    assert_eq!(body, json!({"refresh_token": "ref-saved"}));

    transport.answer(200, &session_json("tok-1", "ref-1"));
    assert_eq!(session.poll(), vec![SessionEvent::SignedIn]);
    let overview = session.overview();
    assert!(overview.supabase_connected);
    assert_eq!(overview.user_email.as_deref(), Some("ana@example.test"));
    assert_eq!(store.saved_token().as_deref(), Some("ref-1"));
}

#[test]
fn a_token_saved_for_another_project_or_malformed_is_never_sent() {
    for value in [
        json!({"url": "https://other.supabase.test", "refresh_token": "ref"}).to_string(),
        json!({"url": PROJECT_URL, "refresh_token": ""}).to_string(),
        json!({"url": PROJECT_URL, "refresh_token": "r".repeat(5000)}).to_string(),
        json!({"url": PROJECT_URL}).to_string(),
        "ref-plain".to_string(),
        String::new(),
    ] {
        let transport = FakeTransport::holding();
        let mut session = configured_at(transport.clone(), ManualClock::at(START));
        session.set_token_store(MemoryStore::holding(&value));
        assert_eq!(sent_count(&transport), 0, "{value}");
        assert!(!session.overview().signing_in);
    }
}

#[test]
fn a_refused_resume_asks_for_the_password_and_forgets_the_token() {
    let transport =
        FakeTransport::replying(400, r#"{"error_description":"Invalid Refresh Token"}"#);
    let mut session = configured_at(transport, ManualClock::at(START));
    let store = MemoryStore::holding(&saved("ref-old"));
    session.set_token_store(store.clone());
    assert_eq!(
        session.poll(),
        vec![SessionEvent::SignInFailed(
            "a sessão anterior expirou; entre de novo".to_string()
        )]
    );
    assert_eq!(*store.value.lock().unwrap(), None);
    assert!(!session.overview().signing_in);
}

#[test]
fn a_resume_that_fails_on_the_way_keeps_the_token_for_next_time() {
    let transport = FakeTransport::replying(502, "Bad Gateway");
    let mut session = configured_at(transport, ManualClock::at(START));
    let store = MemoryStore::holding(&saved("ref-old"));
    session.set_token_store(store.clone());
    let events = session.poll();
    assert!(matches!(
        events.as_slice(),
        [SessionEvent::SignInFailed(message)] if message.starts_with("não foi possível retomar")
    ));
    assert_eq!(store.saved_token().as_deref(), Some("ref-old"));
}

#[test]
fn sign_out_revokes_forgets_and_drops_answers_still_on_the_way() {
    let (mut session, transport, clock, store) = signed_in();
    clock.advance(3540);
    session.poll();
    assert!(session.is_busy());

    session.dispatch("auth.signOut", &Value::Null).unwrap();
    assert!(last_url(&transport).ends_with("/auth/v1/logout?scope=local"));
    assert_eq!(*store.value.lock().unwrap(), None);
    assert!(!session.is_busy());

    // The refresh sent before the sign-out comes back afterwards.
    transport.answer(200, &session_json("tok-late", "ref-late"));
    assert_eq!(session.poll(), vec![]);
    assert!(!session.overview().supabase_connected);
    assert_eq!(*store.value.lock().unwrap(), None);
}

#[test]
fn a_sign_in_that_cannot_be_saved_still_signs_in_and_says_so() {
    let transport = FakeTransport::replying(200, &session_json("tok-1", "ref-1"));
    let mut session = configured_at(transport, ManualClock::at(START));
    session.set_token_store(Arc::new(MemoryStore {
        failing: true,
        ..MemoryStore::default()
    }));
    session
        .dispatch(
            "auth.signIn",
            &json!({"email": "ana@example.test", "password": "segredo"}),
        )
        .unwrap();
    let events = session.poll();
    assert_eq!(events.first(), Some(&SessionEvent::SignedIn));
    assert!(matches!(
        events.get(1),
        Some(SessionEvent::NotRemembered(_))
    ));
    assert!(session.overview().supabase_connected);
}
