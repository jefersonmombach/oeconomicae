use std::panic::{AssertUnwindSafe, catch_unwind};

use std::sync::Arc;

use oeconomicae_engine::{EngineError, FixedClock, Session, SupabaseSession};
use oeconomicae_time::CivilDate;
use serde_json::{Value, json};

fn empty() -> Session {
    Session::new(
        Arc::new(FixedClock(CivilDate::new(2027, 1, 10).unwrap())),
        None,
    )
}

fn with_demo() -> Session {
    let mut session = empty();
    session.load_demo().unwrap();
    session
}

fn signed_in() -> Session {
    let mut session = with_demo();
    session.set_supabase_session(SupabaseSession {
        access_token: "tok".to_string(),
        refresh_token: "ref".to_string(),
        user_id: "uid".to_string(),
        email: "user@example.com".to_string(),
        display_name: None,
    });
    session
}

/// Inputs no command may panic on.
fn hostile_params() -> Vec<Value> {
    let mut deep = json!(0);
    for _ in 0..200 {
        deep = json!([deep]);
    }
    vec![
        Value::Null,
        json!({}),
        json!([]),
        json!(0),
        json!(-1),
        json!(i64::MIN),
        json!(u64::MAX),
        json!(1.5e308),
        json!(""),
        json!("x".repeat(100_000)),
        json!(true),
        json!({"id": null}),
        json!({"amountMinor": "abc", "date": 12}),
        json!({"amountMinor": i64::MAX, "count": -5}),
        json!({"": [], "\u{0}": {}}),
        deep,
    ]
}

#[test]
fn every_command_survives_hostile_params_in_every_state() {
    let sessions = [empty(), with_demo(), signed_in()];
    for spec in empty().commands() {
        for base in &sessions {
            for params in hostile_params() {
                let mut session = base.clone();
                let outcome = catch_unwind(AssertUnwindSafe(|| session.dispatch(spec.id, &params)));
                assert!(
                    outcome.is_ok(),
                    "{} panicked with params {}",
                    spec.id,
                    params.to_string().chars().take(80).collect::<String>()
                );
            }
        }
    }
}

#[test]
fn command_ids_are_unique_and_well_formed() {
    let commands = empty().commands();
    assert!(!commands.is_empty());
    let mut seen = std::collections::HashSet::new();
    for spec in commands {
        assert!(seen.insert(spec.id), "duplicate command id {}", spec.id);
        let segments: Vec<&str> = spec.id.split('.').collect();
        assert!(segments.len() >= 2, "{} needs <domain>.<name>", spec.id);
        for segment in segments {
            let mut chars = segment.chars();
            assert!(
                chars.next().is_some_and(|c| c.is_ascii_lowercase())
                    && chars.all(|c| c.is_ascii_alphanumeric()),
                "{} has a malformed segment",
                spec.id
            );
        }
        assert!(!spec.label.is_empty(), "{} has no label", spec.id);
    }
}

#[test]
fn dispatch_refuses_unknown_and_disabled_commands_without_changing_state() {
    let mut session = empty();
    assert!(matches!(
        session.dispatch("no.such", &Value::Null),
        Err(EngineError::UnknownCommand(_))
    ));
    let before = session.overview();
    assert!(matches!(
        session.dispatch("auth.signOut", &Value::Null),
        Err(EngineError::CommandDisabled { .. })
    ));
    assert_eq!(session.overview(), before);
}

#[test]
fn sign_out_rejects_params_and_keeps_the_session() {
    let mut session = signed_in();
    assert!(matches!(
        session.dispatch("auth.signOut", &json!({"force": true})),
        Err(EngineError::InvalidParams(_))
    ));
    assert!(session.overview().supabase_connected);
    assert_eq!(
        session.dispatch("auth.signOut", &json!({})),
        Ok(Value::Null)
    );
    assert!(!session.overview().supabase_connected);
}
