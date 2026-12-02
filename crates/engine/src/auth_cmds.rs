//! Authentication commands.

use serde_json::Value;

use crate::commands::{CommandSpec, no_params};
use crate::{EngineError, Session};

pub fn specs() -> Vec<CommandSpec> {
    vec![CommandSpec {
        id: "auth.signOut",
        label: "Sair",
        menu: &[],
        shortcut: None,
        params: "{}",
        enabled: signed_in,
        run: sign_out,
    }]
}

fn signed_in(session: &Session) -> Result<(), String> {
    if session.overview().supabase_connected {
        Ok(())
    } else {
        Err("nenhuma sessão ativa".to_string())
    }
}

fn sign_out(session: &mut Session, params: &Value) -> Result<Value, EngineError> {
    no_params(params)?;
    session.sign_out();
    Ok(Value::Null)
}
