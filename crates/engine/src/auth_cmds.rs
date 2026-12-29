//! Authentication commands, and the signed-in user's profile.

use serde_json::Value;

use crate::commands::{CommandSpec, no_params};
use crate::{EngineError, FontSize, Session};

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec {
            id: "auth.signIn",
            label: "Entrar",
            menu: &[],
            shortcut: None,
            params: r#"{"email":string,"password":string}"#,
            enabled: can_sign_in,
            run: sign_in,
        },
        CommandSpec {
            id: "auth.signUp",
            label: "Criar conta",
            menu: &[],
            shortcut: None,
            params: r#"{"email":string,"password":string}"#,
            enabled: can_sign_in,
            run: sign_up,
        },
        CommandSpec {
            id: "auth.signOut",
            label: "Sair",
            menu: &[],
            shortcut: None,
            params: "{}",
            enabled: signed_in,
            run: sign_out,
        },
        CommandSpec {
            id: "profile.setTheme",
            label: "Tema",
            menu: &[],
            shortcut: None,
            params: r#"{"dark":bool}"#,
            enabled: signed_in,
            run: set_theme,
        },
        CommandSpec {
            id: "profile.setFontSize",
            label: "Tamanho da fonte",
            menu: &[],
            shortcut: None,
            params: r#"{"size":"small"|"normal"|"medium"|"large"|"extra_large"}"#,
            enabled: signed_in,
            run: set_font_size,
        },
    ]
}

fn can_sign_in(session: &Session) -> Result<(), String> {
    let overview = session.overview();
    if !overview.supabase_configured {
        Err("Supabase não configurado".to_string())
    } else if overview.supabase_connected {
        Err("já conectado".to_string())
    } else if overview.signing_in {
        Err("conectando...".to_string())
    } else {
        Ok(())
    }
}

/// Starts signing in and returns at once; the outcome arrives as a `SessionEvent` from
/// `Session::poll`.
fn sign_in(session: &mut Session, params: &Value) -> Result<Value, EngineError> {
    let (email, password) = credentials(params)?;
    session.begin_sign_in(email, password)?;
    Ok(Value::Null)
}

/// Starts creating an account and returns at once; the outcome arrives as a `SessionEvent`
/// from `Session::poll`: signed in, or a confirmation e-mail sent.
fn sign_up(session: &mut Session, params: &Value) -> Result<Value, EngineError> {
    let (email, password) = credentials(params)?;
    session.begin_sign_up(email, password)?;
    Ok(Value::Null)
}

fn credentials(params: &Value) -> Result<(&str, &str), EngineError> {
    let invalid = || {
        EngineError::InvalidParams(r#"esperado {"email": texto, "password": texto}"#.to_string())
    };
    let map = params.as_object().ok_or_else(invalid)?;
    if map.len() != 2 {
        return Err(invalid());
    }
    let email = map
        .get("email")
        .and_then(Value::as_str)
        .ok_or_else(invalid)?;
    let password = map
        .get("password")
        .and_then(Value::as_str)
        .ok_or_else(invalid)?;
    Ok((email, password))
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

/// Keeps the theme in the user's profile, so it follows them to every device.
fn set_theme(session: &mut Session, params: &Value) -> Result<Value, EngineError> {
    let dark = params
        .as_object()
        .filter(|map| map.len() == 1)
        .and_then(|map| map.get("dark"))
        .and_then(Value::as_bool)
        .ok_or_else(|| {
            EngineError::InvalidParams(r#"esperado {"dark": true ou false}"#.to_string())
        })?;
    session.save_theme(dark)?;
    Ok(Value::Null)
}

/// Keeps the font size in the user's profile, so it follows them to every device.
fn set_font_size(session: &mut Session, params: &Value) -> Result<Value, EngineError> {
    let size = params
        .as_object()
        .filter(|map| map.len() == 1)
        .and_then(|map| map.get("size"))
        .and_then(Value::as_str)
        .and_then(FontSize::from_key)
        .ok_or_else(|| {
            EngineError::InvalidParams(
                r#"esperado {"size": "small", "normal", "medium", "large" ou "extra_large"}"#
                    .to_string(),
            )
        })?;
    session.save_font_size(size)?;
    Ok(Value::Null)
}
