//! A backup of the household's database as one SQL script: the structure (the migrations this
//! build carries), the users the rows point at, and every row, read through PostgREST as the
//! signed-in user. Run on an empty Supabase project, the script rebuilds the database.
//!
//! Values are copied from the server's JSON text to SQL literals without passing through a
//! number type, so amounts come out exactly as stored.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use oeconomicae_model::HouseholdId;
use serde_json::value::RawValue;

use crate::client::is_identifier;
use crate::{OnDone, StorageError, SupabaseClient};

/// Rows asked for at a time. The server may cap an answer at fewer, so only an empty page ends a
/// table.
const PAGE_ROWS: &str = "1000";

/// Largest script built: it is held in memory until it is saved.
const MAX_BACKUP_BYTES: usize = 256 * 1024 * 1024;

const AUDIT_LOG: &str = "audit_log";

/// The columns that point at `auth.users`: their users must exist before the rows.
const USER_COLUMNS: [&str; 4] = ["user_id", "invited_by", "created_by", "updated_by"];

macro_rules! migrations {
    ($($version:literal $name:literal),+ $(,)?) => {
        &[$((
            $version,
            $name,
            include_str!(concat!(
                "../../../supabase/migrations/", $version, "_", $name, ".sql"
            )),
        )),+]
    };
}

/// Every migration, oldest first: version, name and SQL.
const MIGRATIONS: &[(&str, &str, &str)] = migrations![
    "20261202000001" "households",
    "20261202000002" "fiscal_years",
    "20261202000003" "functions",
    "20261203000004" "year_setup",
    "20261203000005" "cards",
    "20261204000006" "year_boundary",
    "20261204000007" "members",
    "20261205000008" "reopen_year",
    "20261205000009" "reopen_until_end",
    "20261206000010" "move_reopened_cycles",
    "20261206000011" "records_keep_their_cycle",
    "20261210000012" "opening_balance_first_cycle",
    "20261229000013" "close_year",
];

/// A table, the column that names its household and the one its rows are ordered by (unique
/// within the household).
struct Table {
    name: &'static str,
    household: &'static str,
    key: &'static str,
}

const fn table(name: &'static str) -> Table {
    Table {
        name,
        household: "household_id",
        key: "id",
    }
}

/// Every table, each after the ones its rows point at. The audit log is last: it tells whether
/// anything changed while the others were read.
const TABLES: &[Table] = &[
    Table {
        name: "households",
        household: "id",
        key: "id",
    },
    Table {
        name: "household_members",
        household: "household_id",
        key: "user_id",
    },
    table("household_invites"),
    table("fiscal_years"),
    table("money_accounts"),
    table("cycles"),
    table("sections"),
    table("recurring_templates"),
    table("budgets"),
    table("statements"),
    table("installment_plans"),
    table("entries"),
    table("transfers"),
    table("adjustments"),
    table(AUDIT_LOG),
];

/// A row as the server wrote it: each column's JSON text.
type Row<'a> = BTreeMap<String, &'a RawValue>;

/// A backup being read, handed from each answer to the next request.
struct Job {
    client: SupabaseClient,
    access_token: String,
    household: HouseholdId,
    exported_at: String,
    on_done: OnDone<String>,
    /// The key of the newest audit row when the backup started.
    newest_change: Option<String>,
    /// Index in `TABLES` of the table being read, and the key of its last row read.
    table: usize,
    after: Option<String>,
    /// The columns of the statement being written, while one is open.
    columns: Option<Vec<String>>,
    /// The `insert` statements so far.
    data: String,
    /// The users the rows point at, with the e-mail of those still in the household.
    users: BTreeSet<String>,
    emails: BTreeMap<String, String>,
}

impl SupabaseClient {
    /// Reads everything `household` has and writes it as an SQL script; `exported_at` is shown
    /// at its top. Fails when something changed while it was being read, since the rows would
    /// not fit each other.
    pub fn back_up(
        &self,
        access_token: &str,
        household: HouseholdId,
        exported_at: &str,
        on_done: OnDone<String>,
    ) {
        let job = Job {
            client: self.clone(),
            access_token: access_token.to_string(),
            household,
            // One line of a comment, whatever it holds.
            exported_at: exported_at.replace(char::is_control, " "),
            on_done,
            newest_change: None,
            table: 0,
            after: None,
            columns: None,
            data: String::new(),
            users: BTreeSet::new(),
            emails: BTreeMap::new(),
        };
        let filter = format!("eq.{household}");
        self.get_bytes(
            access_token,
            AUDIT_LOG,
            &[
                ("select", "id"),
                ("household_id", &filter),
                ("order", "id.desc"),
                ("limit", "1"),
            ],
            Box::new(move |result| {
                let newest = result.and_then(|body| {
                    let rows = decode(&body)?;
                    rows.last().map(|row| key_of(row, "id")).transpose()
                });
                match newest {
                    Ok(newest) => Job {
                        newest_change: newest,
                        ..job
                    }
                    .read_next(),
                    Err(err) => (job.on_done)(Err(err)),
                }
            }),
        );
    }
}

impl Job {
    /// Asks for the next page, or ends when there is no table left.
    fn read_next(self) {
        let Some(table) = TABLES.get(self.table) else {
            let script = self.script();
            (self.on_done)(script);
            return;
        };
        let household = format!("eq.{}", self.household);
        let order = format!("{}.asc", table.key);
        let after = self.after.as_ref().map(|key| format!("gt.{key}"));
        let mut query = vec![
            ("select", "*"),
            (table.household, household.as_str()),
            ("order", order.as_str()),
            ("limit", PAGE_ROWS),
        ];
        if let Some(after) = &after {
            query.push((table.key, after));
        }
        let (client, token) = (self.client.clone(), self.access_token.clone());
        client.get_bytes(
            &token,
            table.name,
            &query,
            Box::new(move |result| self.take_page(table, result)),
        );
    }

    fn take_page(mut self, table: &Table, result: Result<Vec<u8>, StorageError>) {
        let written = result.and_then(|body| self.write_page(table, &body));
        match written {
            Ok(()) => self.read_next(),
            Err(err) => (self.on_done)(Err(err)),
        }
    }

    /// Writes a page's rows and moves on: to the page after it, or to the next table when it is
    /// empty.
    fn write_page(&mut self, table: &Table, body: &[u8]) -> Result<(), StorageError> {
        let rows = decode(body)?;
        let Some(last) = rows.last() else {
            self.close_statement();
            if table.name == AUDIT_LOG && self.after != self.newest_change {
                return Err(StorageError::InvalidResponse(
                    "os dados mudaram durante a exportação; exporte de novo".to_string(),
                ));
            }
            self.table = self.table.saturating_add(1);
            self.after = None;
            return Ok(());
        };
        let key = key_of(last, table.key)?;
        if self.after.as_ref() == Some(&key) {
            return Err(StorageError::InvalidResponse(format!(
                "a tabela {} repetiu linhas",
                table.name
            )));
        }
        self.after = Some(key);
        // Rows of a table may point at each other, which is checked at the end of a statement:
        // one statement for all of them. The log's point at nothing, and are by far the most.
        if table.name == AUDIT_LOG {
            self.close_statement();
        }
        for row in &rows {
            self.write_row(table, row)?;
            if self.data.len() > MAX_BACKUP_BYTES {
                return Err(StorageError::InvalidResponse(
                    "o banco é grande demais para exportar por aqui".to_string(),
                ));
            }
        }
        Ok(())
    }

    fn write_row(&mut self, table: &Table, row: &Row<'_>) -> Result<(), StorageError> {
        match &self.columns {
            Some(columns) if columns.iter().eq(row.keys()) => self.data.push_str(",\n  ("),
            Some(_) => {
                return Err(StorageError::InvalidResponse(format!(
                    "linhas de {} com colunas diferentes",
                    table.name
                )));
            }
            None => {
                let columns: Vec<String> = row.keys().cloned().collect();
                if let Some(bad) = columns.iter().find(|name| !is_identifier(name)) {
                    return Err(StorageError::InvalidResponse(format!(
                        "coluna inválida em {}: {bad:?}",
                        table.name
                    )));
                }
                // The log's ids are generated, and kept only when asked for.
                let overriding = if table.name == AUDIT_LOG {
                    " overriding system value"
                } else {
                    ""
                };
                let _ = write!(
                    self.data,
                    "\ninsert into public.{} (\"{}\"){overriding} values\n  (",
                    table.name,
                    columns.join("\", \"")
                );
                self.columns = Some(columns);
            }
        }
        for (index, value) in row.values().enumerate() {
            if index > 0 {
                self.data.push_str(", ");
            }
            write_literal(&mut self.data, value)?;
        }
        self.data.push(')');
        // The log names users without pointing at them.
        if table.name != AUDIT_LOG {
            for column in USER_COLUMNS {
                if let Some(user) = row.get(column).and_then(|value| text(value)) {
                    self.users.insert(user);
                }
            }
        }
        if table.name == "household_members"
            && let (Some(user), Some(email)) = (
                row.get("user_id").and_then(|value| text(value)),
                row.get("email").and_then(|value| text(value)),
            )
        {
            self.emails.insert(user, email);
        }
        Ok(())
    }

    fn close_statement(&mut self) {
        if self.columns.take().is_some() {
            self.data.push_str(";\n");
        }
    }

    fn script(&self) -> Result<String, StorageError> {
        // Without its household, what was read is not a backup of anything.
        if self.emails.is_empty() && self.users.is_empty() {
            return Err(StorageError::InvalidResponse(
                "a família não foi encontrada".to_string(),
            ));
        }
        let mut out = format!(
            "\
-- Backup do Oeconomicae: estrutura e dados.
-- Exportado em {}
--
-- Para restaurar, use um projeto NOVO e vazio do Supabase:
--   psql \"<connection string do projeto>\" -v ON_ERROR_STOP=1 -f <este arquivo>
-- ou cole o conteúdo no SQL Editor, se o arquivo for pequeno.
--
-- As senhas não fazem parte do backup. Depois de restaurar, defina uma para cada usuário:
--   update auth.users
--     set encrypted_password = extensions.crypt('SENHA NOVA', extensions.gen_salt('bf'))
--     where email = 'E-MAIL';

set standard_conforming_strings = on;
set client_encoding = 'UTF8';

-- Estrutura ------------------------------------------------------------------------------------

begin;
",
            self.exported_at
        );
        for (version, name, sql) in MIGRATIONS {
            let _ = write!(out, "\n-- {version}_{name}\n\n{}\n", sql.trim_end());
        }
        out.push_str(
            "
-- As migrações já aplicadas, como o Supabase as registra.
create schema if not exists supabase_migrations;
create table if not exists supabase_migrations.schema_migrations (
  version text primary key,
  statements text[],
  name text
);
insert into supabase_migrations.schema_migrations (version, name) values
",
        );
        let versions: Vec<String> = MIGRATIONS
            .iter()
            .map(|(version, name, _)| format!("  ('{version}', '{name}')"))
            .collect();
        out.push_str(&versions.join(",\n"));
        out.push_str(
            "
on conflict (version) do nothing;

commit;

-- Dados ----------------------------------------------------------------------------------------

begin;

",
        );
        self.write_users(&mut out);
        out.push_str(
            "
-- As regras do app valem para mudanças, não para a volta do que já foi aceito.
",
        );
        for table in TABLES {
            let _ = writeln!(
                out,
                "alter table public.{} disable trigger user;",
                table.name
            );
        }
        out.push_str(&self.data);
        out.push('\n');
        for table in TABLES {
            let _ = writeln!(
                out,
                "alter table public.{} enable trigger user;",
                table.name
            );
        }
        out.push_str(
            "
select setval(
  pg_get_serial_sequence('public.audit_log', 'id'),
  (select coalesce(max(id), 0) + 1 from public.audit_log),
  false
);

commit;
",
        );
        Ok(out)
    }

    /// The users, without a password. Auth fails to read a user whose token columns are null.
    fn write_users(&self, out: &mut String) {
        out.push_str("-- Usuários, sem senha; sem e-mail, os que já saíram da família.\n");
        for user in &self.users {
            let id = quoted(user);
            let email = self.emails.get(user).map(|email| quoted(email));
            let _ = write!(
                out,
                "\
insert into auth.users (instance_id, id, aud, role, email, email_confirmed_at, \
raw_app_meta_data, raw_user_meta_data, created_at, updated_at, confirmation_token, \
recovery_token, email_change_token_new, email_change)
  values ('00000000-0000-0000-0000-000000000000', {id}, 'authenticated', 'authenticated', \
{}, now(), '{{\"provider\": \"email\", \"providers\": [\"email\"]}}', '{{}}', now(), now(), \
'', '', '', '')
  on conflict (id) do nothing;
",
                email.as_deref().unwrap_or("null")
            );
            if let Some(email) = email {
                let _ = write!(
                    out,
                    "\
insert into auth.identities (provider_id, user_id, identity_data, provider, last_sign_in_at, \
created_at, updated_at)
  values ({id}, {id}, jsonb_build_object('sub', {id}, 'email', {email}, 'email_verified', true), \
'email', now(), now(), now())
  on conflict do nothing;
"
                );
            }
        }
    }
}

fn decode(body: &[u8]) -> Result<Vec<Row<'_>>, StorageError> {
    serde_json::from_slice(body)
        .map_err(|e| StorageError::InvalidResponse(format!("JSON inválido: {e}")))
}

/// The text of a JSON string.
fn text(value: &RawValue) -> Option<String> {
    serde_json::from_str(value.get()).ok()
}

/// The value of column `key`, as a filter takes it.
fn key_of(row: &Row<'_>, key: &str) -> Result<String, StorageError> {
    row.get(key)
        .map(|value| text(value).unwrap_or_else(|| value.get().to_string()))
        .ok_or_else(|| StorageError::InvalidResponse(format!("linha sem {key}")))
}

/// Writes a JSON value as an SQL literal: an object or array as the text of a `jsonb`.
fn write_literal(out: &mut String, value: &RawValue) -> Result<(), StorageError> {
    let json = value.get();
    match json.as_bytes().first() {
        Some(b'"') => {
            let text = text(value)
                .ok_or_else(|| StorageError::InvalidResponse("texto inválido".to_string()))?;
            out.push_str(&quoted(&text));
        }
        Some(b'{' | b'[') => out.push_str(&quoted(json)),
        // Numbers, `true`, `false` and `null` read the same in SQL.
        _ => out.push_str(json),
    }
    Ok(())
}

/// An SQL string literal (`standard_conforming_strings` is on: only the quote is special).
fn quoted(text: &str) -> String {
    format!("'{}'", text.replace('\'', "''"))
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    /// A migration or table missing here would be missing from every backup.
    #[test]
    fn every_migration_and_table_is_backed_up() {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../supabase/migrations");
        let mut files: Vec<String> = std::fs::read_dir(folder)
            .unwrap()
            .map(|file| file.unwrap().file_name().into_string().unwrap())
            .collect();
        files.sort();
        let carried: Vec<String> = MIGRATIONS
            .iter()
            .map(|(version, name, _)| format!("{version}_{name}.sql"))
            .collect();
        assert_eq!(carried, files);

        let mut created: Vec<&str> = MIGRATIONS
            .iter()
            .flat_map(|(_, _, sql)| sql.lines())
            .filter_map(|line| line.trim().strip_prefix("create table public."))
            .filter_map(|rest| rest.split([' ', '(']).next())
            .collect();
        created.sort_unstable();
        let mut tables: Vec<&str> = TABLES.iter().map(|table| table.name).collect();
        tables.sort_unstable();
        assert_eq!(tables, created);
    }

    #[test]
    fn values_become_literals_unchanged() {
        for (json, sql) in [
            ("null", "null"),
            ("true", "true"),
            ("-999999999999.10", "-999999999999.10"),
            (r#""d'água \u00e9 \\ \n""#, "'d''água é \\ \n'"),
            (
                r#"{"a": "x'y", "b": 1.50}"#,
                r#"'{"a": "x''y", "b": 1.50}'"#,
            ),
        ] {
            let value: &RawValue = serde_json::from_str(json).unwrap();
            let mut out = String::new();
            write_literal(&mut out, value).unwrap();
            assert_eq!(out, sql);
        }
    }
}
