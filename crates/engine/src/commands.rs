//! Command registry: every user-visible action is a [`CommandSpec`] dispatched by id.
//!
//! The UI, tests and (later) automation all go through [`crate::Session::dispatch`], so an action
//! that works in one works in all of them. Each area keeps its commands in its own
//! `<area>_cmds.rs` module exposing `specs()`, appended to the list in [`registry`].

use std::sync::OnceLock;

use serde_json::Value;

use crate::{EngineError, Session};

/// Returns `Err(reason)` when the command cannot run in the current session state.
pub type Enabled = fn(&Session) -> Result<(), String>;

/// Runs the command. Must validate `params` and return `Err` (never panic) for any input.
pub type Run = fn(&mut Session, &Value) -> Result<Value, EngineError>;

/// One registered command.
#[derive(Debug, Clone, Copy)]
pub struct CommandSpec {
    /// Stable id, `<domain>.<noun>.<verb>` style (e.g. `auth.signOut`).
    pub id: &'static str,
    /// User-facing label.
    pub label: &'static str,
    /// Menu path; empty when the command has no menu entry.
    pub menu: &'static [&'static str],
    /// Default keyboard shortcut, if any.
    pub shortcut: Option<&'static str>,
    /// Short schema of the params, e.g. `{"entryId":uuid,"amountMinor":i64}`; `{}` for none.
    pub params: &'static str,
    pub enabled: Enabled,
    pub run: Run,
}

/// All registered commands, in registry order.
pub fn registry() -> &'static [CommandSpec] {
    static REGISTRY: OnceLock<Vec<CommandSpec>> = OnceLock::new();
    REGISTRY.get_or_init(|| {
        let mut v = Vec::new();
        v.extend(crate::auth_cmds::specs());
        v.extend(crate::year_cmds::specs());
        v.extend(crate::member_cmds::specs());
        v.extend(crate::config_cmds::specs());
        v.extend(crate::record_cmds::specs());
        v.extend(crate::card_cmds::specs());
        v.extend(crate::health::specs());
        v.extend(crate::backup_cmds::specs());
        v
    })
}

/// Looks a command up by id.
pub fn find(id: &str) -> Option<&'static CommandSpec> {
    registry().iter().find(|spec| spec.id == id)
}

/// Param check for commands that take no parameters: accepts `null` or `{}`.
pub fn no_params(params: &Value) -> Result<(), EngineError> {
    match params {
        Value::Null => Ok(()),
        Value::Object(map) if map.is_empty() => Ok(()),
        _ => Err(EngineError::InvalidParams(
            "este comando não recebe parâmetros".to_string(),
        )),
    }
}

/// `enabled` predicate for commands that are always available.
pub fn always(_: &Session) -> Result<(), String> {
    Ok(())
}
