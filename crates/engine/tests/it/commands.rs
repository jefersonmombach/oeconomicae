use std::panic::{AssertUnwindSafe, catch_unwind};

use oeconomicae_engine::{EngineError, Session};
use serde_json::{Value, json};

use crate::support::{
    FakeTransport, configured, configuring, empty, operating, signed_in, with_demo,
};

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
    let states: [fn() -> Session; 7] = [
        empty,
        with_demo,
        || configured(FakeTransport::replying(400, "{}")),
        || configured(FakeTransport::holding()),
        signed_in,
        configuring,
        operating,
    ];
    for spec in empty().commands() {
        for state in states {
            for params in hostile_params() {
                let mut session = state();
                let outcome = catch_unwind(AssertUnwindSafe(|| session.dispatch(spec.id, &params)));
                assert!(
                    outcome.is_ok(),
                    "{} panicked with params {}",
                    spec.id,
                    params.to_string().chars().take(80).collect::<String>()
                );
                let _ = session.poll();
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
