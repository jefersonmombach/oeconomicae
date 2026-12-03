use oeconomicae_engine::{EngineError, SessionEvent};
use serde_json::json;

use crate::support::{FakeTransport, SESSION_JSON, configured, empty};

fn credentials() -> serde_json::Value {
    json!({"email": "ana@example.test", "password": "segredo"})
}

#[test]
fn sign_in_returns_at_once_and_its_result_arrives_through_poll() {
    let transport = FakeTransport::holding();
    let mut session = configured(transport.clone());

    session.dispatch("auth.signIn", &credentials()).unwrap();
    assert!(session.overview().signing_in);
    assert!(session.is_busy());
    assert_eq!(session.poll(), vec![]);
    // A second attempt waits for the first.
    assert!(matches!(
        session.dispatch("auth.signIn", &credentials()),
        Err(EngineError::CommandDisabled { .. })
    ));
    assert_eq!(transport.sent.lock().unwrap().len(), 1);

    transport.answer(200, SESSION_JSON);
    assert_eq!(session.poll(), vec![SessionEvent::SignedIn]);
    let overview = session.overview();
    assert!(overview.supabase_connected);
    assert!(!overview.signing_in);
    assert_eq!(overview.user_email.as_deref(), Some("ana@example.test"));
    assert_eq!(overview.user_display_name.as_deref(), Some("Ana"));
    assert!(matches!(
        session.dispatch("auth.signIn", &credentials()),
        Err(EngineError::CommandDisabled { .. })
    ));
}

#[test]
fn a_failed_sign_in_reports_why_and_can_be_retried() {
    let transport = FakeTransport::replying(
        400,
        r#"{"error":"invalid_grant","error_description":"Invalid login credentials"}"#,
    );
    let mut session = configured(transport.clone());
    session.dispatch("auth.signIn", &credentials()).unwrap();
    assert_eq!(
        session.poll(),
        vec![SessionEvent::SignInFailed(
            "falha na autenticação: Invalid login credentials".to_string()
        )]
    );
    assert!(!session.overview().supabase_connected);
    assert!(!session.is_busy());
    assert!(session.dispatch("auth.signIn", &credentials()).is_ok());
}

#[test]
fn sign_in_checks_its_params_before_any_request() {
    let transport = FakeTransport::holding();
    let mut session = configured(transport.clone());
    for params in [
        json!(null),
        json!({}),
        json!({"email": "a@b.test"}),
        json!({"email": "a@b.test", "password": 123}),
        json!({"email": "a@b.test", "password": "x", "extra": true}),
        json!(["a@b.test", "x"]),
    ] {
        assert!(matches!(
            session.dispatch("auth.signIn", &params),
            Err(EngineError::InvalidParams(_))
        ));
    }
    assert!(transport.sent.lock().unwrap().is_empty());
    assert!(!session.is_busy());
}

#[test]
fn sign_in_needs_a_supabase_project() {
    let mut session = empty();
    assert!(matches!(
        session.dispatch("auth.signIn", &credentials()),
        Err(EngineError::CommandDisabled { .. })
    ));
}
