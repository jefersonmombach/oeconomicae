//! The backup of the household's database as an SQL script. The session builds it; the UI hands
//! it to the user, since where a file goes depends on the platform.

use oeconomicae_time::Timestamp;
use serde_json::Value;

use crate::commands::{CommandSpec, no_params};
use crate::{Completion, EngineError, Session};

pub fn specs() -> Vec<CommandSpec> {
    vec![CommandSpec {
        id: "backup.export",
        label: "Exportar backup (SQL)",
        menu: &[],
        shortcut: None,
        params: "{}",
        enabled: can_export,
        run: export,
    }]
}

/// A finished backup, to be saved as a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Backup {
    pub file_name: String,
    pub sql: String,
}

fn can_export(session: &Session) -> Result<(), String> {
    session.ready_to_write()?;
    if session.refreshing {
        return Err("o login está sendo renovado".to_string());
    }
    session
        .household_id()
        .map(|_| ())
        .ok_or_else(|| "nenhuma família carregada".to_string())
}

/// Starts reading the database; the script arrives through [`Session::poll`] as `BackupReady`.
fn export(session: &mut Session, params: &Value) -> Result<Value, EngineError> {
    no_params(params)?;
    let client = session
        .supabase
        .clone()
        .ok_or(EngineError::SupabaseNotConfigured)?;
    let (Some(token), Some(household)) = (
        session
            .supabase_session
            .as_ref()
            .map(|signed_in| signed_in.access_token.clone()),
        session.household_id(),
    ) else {
        return Err(EngineError::Auth("nenhuma sessão ativa".to_string()));
    };
    let now = session
        .local_time(Timestamp::from_unix_seconds(
            session.clock.now_unix_seconds(),
        ))
        .ok_or_else(|| EngineError::InvalidParams("a data do aparelho é inválida".to_string()))?;
    let file_name = format!(
        "oeconomicae-backup-{}-{:02}{:02}.sql",
        now.date, now.hour, now.minute
    );
    let inbox = session.inbox_tx.clone();
    let epoch = session.auth_epoch;
    session.backing_up = true;
    client.back_up(
        &token,
        household,
        &now.to_br_string(),
        Box::new(move |result| {
            let _ = inbox.send(Completion::Backup {
                epoch,
                result: result.map(|sql| Backup { file_name, sql }),
            });
        }),
    );
    Ok(Value::Null)
}
