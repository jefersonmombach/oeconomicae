//! The backup of the database (`backup.export`).

use oeconomicae_engine::{Backup, EngineError, Session, SessionEvent, Value, Waiting};
use oeconomicae_storage::StorageError;

use crate::support::{
    ANA, BIA, FakeTransport, HOUSEHOLD, configured, operating, with_year, year_2027,
};

/// Someone who left the family.
const CAIO: &str = "00000000-0000-0000-0000-0000000000d1";

/// The table of the last request and its filters.
fn asked(transport: &FakeTransport) -> (String, String) {
    let sent = transport.sent.lock().unwrap();
    let (_, path) = sent.last().unwrap().url.split_once("/rest/v1/").unwrap();
    let (table, query) = path.split_once('?').unwrap();
    (table.to_string(), query.to_string())
}

/// Exports a small database whose log ends at row 7, answering `log` as the log's rows.
/// Returns how it ended and the tables' order.
fn export(log: &str) -> (Vec<SessionEvent>, Vec<String>) {
    let (mut session, transport) = with_year("operating", &year_2027("operating", true));
    session.dispatch("backup.export", &Value::Null).unwrap();
    assert_eq!(session.waiting(), Some(Waiting::BackingUp));
    assert!(session.check_enabled("backup.export").is_err());
    assert_eq!(asked(&transport).0, "audit_log");
    transport.answer(200, r#"[{"id":7}]"#);

    let mut tables = Vec::new();
    while session.waiting().is_some() {
        let (table, query) = asked(&transport);
        // Only the family's rows, whatever the policies let through.
        assert!(query.contains(&format!("eq.{HOUSEHOLD}")), "{query}");
        // A table ends with an empty page: the server may send fewer rows than asked for.
        let more = query.contains("gt.");
        let rows = match table.as_str() {
            _ if more => "[]".to_string(),
            "households" => format!(r#"[{{"id":"{HOUSEHOLD}","name":"Casa d'Ana"}}]"#),
            "household_members" => format!(
                r#"[{{"user_id":"{ANA}","email":"ana@example.test"}},
                    {{"user_id":"{BIA}","email":"bia@example.test"}}]"#
            ),
            "entries" => format!(
                r#"[{{"id":"e1","planned":1234567890.10,"statement_id":null,"created_by":"{CAIO}"}}]"#
            ),
            "audit_log" => log.to_string(),
            _ => "[]".to_string(),
        };
        if !more {
            tables.push(table);
        }
        transport.answer(200, &rows);
        let events = session.poll();
        if !events.is_empty() {
            return (events, tables);
        }
    }
    panic!("the backup ended without an event");
}

#[test]
fn a_backup_holds_the_structure_the_users_and_every_row() {
    let (events, tables) = export(r#"[{"id":7,"new_row":{"amount":1.50}}]"#);
    let [SessionEvent::BackupReady(Backup { file_name, sql })] = events.as_slice() else {
        panic!("{events:?}");
    };
    assert!(
        file_name.starts_with("oeconomicae-backup-20"),
        "{file_name}"
    );
    assert!(file_name.ends_with(".sql"));
    assert_eq!(tables.len(), 15);
    let mut from = 0;
    // In this order: rows only after what they point at.
    for part in [
        "create table public.households",
        "close_fiscal_year",
        "'ana@example.test'",
        "disable trigger user;",
        "insert into public.households (\"id\", \"name\") values",
        "'Casa d''Ana'",
        "insert into public.household_members",
        "insert into public.entries",
        // Exactly as the server wrote it.
        "1234567890.10, null)",
        "insert into public.audit_log (\"id\", \"new_row\") overriding system value values",
        "(7, '{\"amount\":1.50}')",
        "enable trigger user;",
    ] {
        let at = sql[from..].find(part);
        from += at.unwrap_or_else(|| panic!("no {part} after byte {from}"));
    }
    // Who left the family still exists for the entries they created.
    assert!(sql.contains(&format!("'{CAIO}', 'authenticated', 'authenticated', null")));
}

#[test]
fn a_change_during_the_backup_spoils_it() {
    let (events, _) = export(r#"[{"id":7},{"id":8}]"#);
    assert!(
        matches!(events.as_slice(), [SessionEvent::BackupFailed(err)] if err.contains("mudaram")),
        "{events:?}"
    );
}

#[test]
fn a_refused_page_ends_the_backup() {
    let (mut session, transport) = with_year("operating", &year_2027("operating", true));
    session.dispatch("backup.export", &Value::Null).unwrap();
    transport.answer(200, "[]");
    transport.answer(500, r#"{"message":"fora do ar"}"#);
    assert_eq!(
        session.poll(),
        vec![SessionEvent::BackupFailed(
            StorageError::Api {
                status: 500,
                code: None,
                message: "fora do ar".to_string(),
            }
            .to_string()
        )]
    );
    // It can be asked for again.
    assert_eq!(session.waiting(), None);
    assert!(session.check_enabled("backup.export").is_ok());
}

#[test]
fn there_is_nothing_to_back_up_before_signing_in() {
    let refused = |session: &mut Session| {
        matches!(
            session.dispatch("backup.export", &Value::Null),
            Err(EngineError::CommandDisabled { .. })
        )
    };
    assert!(refused(&mut configured(FakeTransport::holding())));
    assert!(!refused(&mut operating()));
}
