//! Supabase over HTTP: Auth (password sign-in), PostgREST (tables) and RPC (database
//! functions). Every call is non-blocking and reports through an [`OnDone`] callback.

use std::fmt::Write as _;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::http::{HttpRequest, HttpResponse, HttpTransport, Method, OnDone};
use crate::{StorageError, SupabaseConfig};

/// Longest accepted e-mail and password, so a hostile input never builds a huge request.
const MAX_EMAIL_CHARS: usize = 320;
const MAX_PASSWORD_CHARS: usize = 1024;

/// An authenticated Supabase user session returned by Auth (GoTrue).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SupabaseSession {
    pub access_token: String,
    pub refresh_token: String,
    pub user_id: String,
    pub email: String,
    pub display_name: Option<String>,
}

#[derive(Serialize)]
struct PasswordGrantRequest<'a> {
    email: &'a str,
    password: &'a str,
}

#[derive(Deserialize)]
struct AuthTokenResponse {
    access_token: String,
    refresh_token: String,
    user: AuthUserResponse,
}

#[derive(Deserialize)]
struct AuthUserResponse {
    id: String,
    email: Option<String>,
    user_metadata: Option<AuthUserMetadata>,
}

#[derive(Deserialize)]
struct AuthUserMetadata {
    display_name: Option<String>,
    full_name: Option<String>,
    name: Option<String>,
}

#[derive(Deserialize)]
struct AuthErrorResponse {
    error_description: Option<String>,
    msg: Option<String>,
    message: Option<String>,
    error: Option<String>,
}

/// PostgREST's error body.
#[derive(Deserialize)]
struct ApiErrorResponse {
    code: Option<String>,
    message: Option<String>,
    hint: Option<String>,
}

/// A Supabase project reached over a [`HttpTransport`]. Cheap to clone.
#[derive(Debug, Clone)]
pub struct SupabaseClient {
    config: SupabaseConfig,
    transport: Arc<dyn HttpTransport>,
}

impl SupabaseClient {
    pub fn new(config: SupabaseConfig, transport: Arc<dyn HttpTransport>) -> Self {
        Self { config, transport }
    }

    pub fn config(&self) -> &SupabaseConfig {
        &self.config
    }

    /// Signs in with e-mail and password.
    pub fn sign_in_with_password(
        &self,
        email: &str,
        password: &str,
        on_done: OnDone<SupabaseSession>,
    ) {
        let email = email.trim().to_string();
        if email.is_empty() || password.is_empty() {
            on_done(Err(StorageError::AuthFailed(
                "informe e-mail e senha".to_string(),
            )));
            return;
        }
        if email.chars().count() > MAX_EMAIL_CHARS || password.chars().count() > MAX_PASSWORD_CHARS
        {
            on_done(Err(StorageError::AuthFailed(
                "e-mail ou senha longos demais".to_string(),
            )));
            return;
        }
        let body = match serde_json::to_vec(&PasswordGrantRequest {
            email: &email,
            password,
        }) {
            Ok(body) => body,
            Err(err) => {
                on_done(Err(StorageError::InvalidRequest(err.to_string())));
                return;
            }
        };
        let mut headers = vec![
            ("apikey".to_string(), self.config.anon_key.clone()),
            ("Content-Type".to_string(), "application/json".to_string()),
        ];
        // Legacy anon keys are JWTs and also go as the bearer; publishable keys do not.
        if self.config.anon_key.starts_with("eyJ") {
            headers.push((
                "Authorization".to_string(),
                format!("Bearer {}", self.config.anon_key),
            ));
        }
        let request = HttpRequest {
            method: Method::Post,
            url: format!("{}/auth/v1/token?grant_type=password", self.config.url),
            headers,
            body: Some(body),
        };
        self.transport.fetch(
            request,
            Box::new(move |result| {
                on_done(result.and_then(|response| {
                    parse_auth_response(
                        response.status,
                        &String::from_utf8_lossy(&response.body),
                        &email,
                    )
                }));
            }),
        );
    }

    /// A PostgREST request on `table` as the signed-in user: `query` holds the filters and
    /// options (`[("select", "*"), ("fiscal_year_id", "eq.<uuid>")]`), `body` the rows to
    /// insert or the fields to change. Writes return the affected rows. The result is the
    /// response JSON (`null` when empty).
    pub fn rest(
        &self,
        access_token: &str,
        method: Method,
        table: &str,
        query: &[(&str, &str)],
        body: Option<&Value>,
        on_done: OnDone<Value>,
    ) {
        if !is_identifier(table) {
            on_done(Err(StorageError::InvalidRequest(format!(
                "nome de tabela inválido: {table:?}"
            ))));
            return;
        }
        let mut url = format!("{}/rest/v1/{table}", self.config.url);
        for (index, (key, value)) in query.iter().enumerate() {
            url.push(if index == 0 { '?' } else { '&' });
            percent_encode_into(&mut url, key);
            url.push('=');
            percent_encode_into(&mut url, value);
        }
        self.send_json(access_token, method, url, body, on_done);
    }

    /// Calls database function `function` with named `args` as the signed-in user.
    pub fn rpc(&self, access_token: &str, function: &str, args: &Value, on_done: OnDone<Value>) {
        if !is_identifier(function) {
            on_done(Err(StorageError::InvalidRequest(format!(
                "nome de função inválido: {function:?}"
            ))));
            return;
        }
        let url = format!("{}/rest/v1/rpc/{function}", self.config.url);
        self.send_json(access_token, Method::Post, url, Some(args), on_done);
    }

    fn send_json(
        &self,
        access_token: &str,
        method: Method,
        url: String,
        body: Option<&Value>,
        on_done: OnDone<Value>,
    ) {
        let body = match body.map(serde_json::to_vec).transpose() {
            Ok(body) => body,
            Err(err) => {
                on_done(Err(StorageError::InvalidRequest(err.to_string())));
                return;
            }
        };
        let mut headers = vec![
            ("apikey".to_string(), self.config.anon_key.clone()),
            (
                "Authorization".to_string(),
                format!("Bearer {access_token}"),
            ),
            ("Accept".to_string(), "application/json".to_string()),
        ];
        if body.is_some() {
            headers.push(("Content-Type".to_string(), "application/json".to_string()));
        }
        if method != Method::Get {
            headers.push(("Prefer".to_string(), "return=representation".to_string()));
        }
        let request = HttpRequest {
            method,
            url,
            headers,
            body,
        };
        self.transport.fetch(
            request,
            Box::new(move |result| on_done(result.and_then(parse_api_response))),
        );
    }
}

/// Reads an Auth token response: the session on success, the server's message otherwise.
pub fn parse_auth_response(
    status: u16,
    body: &str,
    fallback_email: &str,
) -> Result<SupabaseSession, StorageError> {
    if (200..300).contains(&status) {
        let parsed: AuthTokenResponse = serde_json::from_str(body)
            .map_err(|e| StorageError::InvalidResponse(format!("JSON inválido: {e}")))?;
        let display_name = parsed
            .user
            .user_metadata
            .and_then(|meta| meta.display_name.or(meta.full_name).or(meta.name))
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        return Ok(SupabaseSession {
            access_token: parsed.access_token,
            refresh_token: parsed.refresh_token,
            user_id: parsed.user.id,
            email: parsed
                .user
                .email
                .unwrap_or_else(|| fallback_email.to_string()),
            display_name,
        });
    }

    let msg = serde_json::from_str::<AuthErrorResponse>(body)
        .ok()
        .and_then(|e| e.error_description.or(e.msg).or(e.message).or(e.error))
        .unwrap_or_else(|| format!("HTTP {status}"));
    Err(StorageError::AuthFailed(msg))
}

/// Reads a PostgREST response: its JSON on success (`null` when empty), the error otherwise.
fn parse_api_response(response: HttpResponse) -> Result<Value, StorageError> {
    if (200..300).contains(&response.status) {
        if response.body.iter().all(u8::is_ascii_whitespace) {
            return Ok(Value::Null);
        }
        return serde_json::from_slice(&response.body)
            .map_err(|e| StorageError::InvalidResponse(format!("JSON inválido: {e}")));
    }
    let parsed = serde_json::from_slice::<ApiErrorResponse>(&response.body).ok();
    let (code, message, hint) = match parsed {
        Some(err) => (err.code, err.message, err.hint),
        None => (None, None, None),
    };
    let mut message = message.unwrap_or_else(|| format!("HTTP {}", response.status));
    if let Some(hint) = hint.filter(|h| !h.trim().is_empty()) {
        message = format!("{message} ({hint})");
    }
    Err(StorageError::Api {
        status: response.status,
        code,
        message,
    })
}

/// A PostgreSQL identifier the app uses for tables and functions: `[a-z_][a-z0-9_]*`, at most
/// 63 characters.
fn is_identifier(name: &str) -> bool {
    let mut chars = name.chars();
    name.len() <= 63
        && chars
            .next()
            .is_some_and(|c| c.is_ascii_lowercase() || c == '_')
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

/// Percent-encodes everything except RFC 3986 unreserved characters.
fn percent_encode_into(out: &mut String, text: &str) {
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            out.push(char::from(byte));
        } else {
            let _ = write!(out, "%{byte:02X}");
        }
    }
}
