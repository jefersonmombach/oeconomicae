//! Supabase over HTTP: Auth (password sign-in), PostgREST (tables) and RPC (database
//! functions). Every call is non-blocking and reports through an [`OnDone`] callback.

use std::fmt::Write as _;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use oeconomicae_model::FiscalYearId;

use crate::http::{HttpRequest, HttpResponse, HttpTransport, Method, OnDone};
use crate::rows::{self, Household, LoadedYear, PendingInvite, YearSummary};
use crate::{StorageError, SupabaseConfig};

/// Longest accepted e-mail, password and refresh token, so a hostile input never builds a huge
/// request.
const MAX_EMAIL_CHARS: usize = 320;
const MAX_PASSWORD_CHARS: usize = 1024;
pub const MAX_REFRESH_TOKEN_CHARS: usize = 4096;

/// How large the user wants the app's text, and with it every field, button and gap.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FontSize {
    Small,
    Normal,
    Medium,
    Large,
    ExtraLarge,
}

impl FontSize {
    pub const ALL: [Self; 5] = [
        Self::Small,
        Self::Normal,
        Self::Medium,
        Self::Large,
        Self::ExtraLarge,
    ];

    /// How it is kept in the Auth profile (`user_metadata.font_size`).
    pub const fn key(self) -> &'static str {
        match self {
            Self::Small => "small",
            Self::Normal => "normal",
            Self::Medium => "medium",
            Self::Large => "large",
            Self::ExtraLarge => "extra_large",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|size| size.key() == key)
    }
}

/// Access-token lifetime assumed when Auth does not say (Supabase's default).
const DEFAULT_EXPIRES_IN_SECONDS: u64 = 3600;

/// An authenticated Supabase user session returned by Auth (GoTrue).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SupabaseSession {
    pub access_token: String,
    pub refresh_token: String,
    pub user_id: String,
    pub email: String,
    pub display_name: Option<String>,
    /// The theme the user chose (`true` for dark), kept in their Auth profile; `None` until
    /// they choose one.
    #[serde(default)]
    pub dark_theme: Option<bool>,
    /// The font size the user chose, kept in their Auth profile; `None` until they choose one.
    #[serde(default)]
    pub font_size: Option<FontSize>,
    /// Seconds the access token stays valid from when it was issued.
    pub expires_in: u64,
}

#[derive(Serialize)]
struct PasswordGrantRequest<'a> {
    email: &'a str,
    password: &'a str,
}

#[derive(Serialize)]
struct RefreshGrantRequest<'a> {
    refresh_token: &'a str,
}

#[derive(Deserialize)]
struct AuthTokenResponse {
    access_token: String,
    refresh_token: String,
    expires_in: Option<u64>,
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
    theme: Option<String>,
    font_size: Option<String>,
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
        let body = match credentials(email, password) {
            Ok(body) => body,
            Err(err) => {
                on_done(Err(err));
                return;
            }
        };
        let email = email.trim().to_string();
        self.token_grant("password", body, email, on_done);
    }

    /// Creates an account with e-mail and password (Auth's public sign-up). When the project
    /// confirms e-mails first, the answer is `None` and the user signs in after confirming;
    /// otherwise it is the new account's session.
    pub fn sign_up(&self, email: &str, password: &str, on_done: OnDone<Option<SupabaseSession>>) {
        let body = match credentials(email, password) {
            Ok(body) => body,
            Err(err) => {
                on_done(Err(err));
                return;
            }
        };
        let email = email.trim().to_string();
        let request = HttpRequest {
            method: Method::Post,
            url: format!("{}/auth/v1/signup", self.config.url),
            headers: self.auth_json_headers(),
            body: Some(body),
        };
        self.transport.fetch(
            request,
            Box::new(move |result| {
                on_done(result.and_then(|response| {
                    parse_sign_up_response(
                        response.status,
                        &String::from_utf8_lossy(&response.body),
                        &email,
                    )
                }));
            }),
        );
    }

    /// Trades a refresh token for a new session (with a new refresh token: Auth rotates them).
    pub fn refresh_session(&self, refresh_token: &str, on_done: OnDone<SupabaseSession>) {
        if refresh_token.is_empty() || refresh_token.chars().count() > MAX_REFRESH_TOKEN_CHARS {
            on_done(Err(StorageError::AuthFailed(
                "token de renovação inválido".to_string(),
            )));
            return;
        }
        match serde_json::to_vec(&RefreshGrantRequest { refresh_token }) {
            Ok(body) => self.token_grant("refresh_token", body, String::new(), on_done),
            Err(err) => on_done(Err(StorageError::InvalidRequest(err.to_string()))),
        }
    }

    /// Ends the session on the server, so its refresh token stops working.
    pub fn sign_out(&self, access_token: &str, on_done: OnDone<()>) {
        let mut headers = self.auth_headers();
        headers.push((
            "Authorization".to_string(),
            format!("Bearer {access_token}"),
        ));
        let request = HttpRequest {
            method: Method::Post,
            url: format!("{}/auth/v1/logout?scope=local", self.config.url),
            headers,
            body: None,
        };
        self.transport.fetch(
            request,
            Box::new(move |result| {
                on_done(result.and_then(|response| {
                    if (200..300).contains(&response.status) {
                        Ok(())
                    } else {
                        Err(auth_error(
                            response.status,
                            &String::from_utf8_lossy(&response.body),
                        ))
                    }
                }));
            }),
        );
    }

    /// Keeps the user's theme in their Auth profile (`user_metadata.theme`, `dark` or `light`),
    /// so it follows them to every device.
    pub fn save_theme(&self, access_token: &str, dark: bool, on_done: OnDone<()>) {
        let theme = if dark { "dark" } else { "light" };
        self.save_profile(access_token, serde_json::json!({ "theme": theme }), on_done);
    }

    /// Keeps the user's font size in their Auth profile (`user_metadata.font_size`).
    pub fn save_font_size(&self, access_token: &str, size: FontSize, on_done: OnDone<()>) {
        self.save_profile(
            access_token,
            serde_json::json!({ "font_size": size.key() }),
            on_done,
        );
    }

    /// Merges `data` into the user's Auth profile (`user_metadata`); keys it leaves out stay.
    fn save_profile(&self, access_token: &str, data: Value, on_done: OnDone<()>) {
        let mut headers = self.auth_headers();
        headers.push((
            "Authorization".to_string(),
            format!("Bearer {access_token}"),
        ));
        headers.push(("Content-Type".to_string(), "application/json".to_string()));
        let body = serde_json::json!({ "data": data });
        let request = HttpRequest {
            method: Method::Put,
            url: format!("{}/auth/v1/user", self.config.url),
            headers,
            body: Some(body.to_string().into_bytes()),
        };
        self.transport.fetch(
            request,
            Box::new(move |result| {
                on_done(result.and_then(|response| {
                    if (200..300).contains(&response.status) {
                        Ok(())
                    } else {
                        Err(auth_error(
                            response.status,
                            &String::from_utf8_lossy(&response.body),
                        ))
                    }
                }));
            }),
        );
    }

    /// Posts a grant to Auth's token endpoint and reads the session it returns.
    fn token_grant(
        &self,
        grant_type: &str,
        body: Vec<u8>,
        fallback_email: String,
        on_done: OnDone<SupabaseSession>,
    ) {
        let request = HttpRequest {
            method: Method::Post,
            url: format!("{}/auth/v1/token?grant_type={grant_type}", self.config.url),
            headers: self.auth_json_headers(),
            body: Some(body),
        };
        self.transport.fetch(
            request,
            Box::new(move |result| {
                on_done(result.and_then(|response| {
                    parse_auth_response(
                        response.status,
                        &String::from_utf8_lossy(&response.body),
                        &fallback_email,
                    )
                }));
            }),
        );
    }

    /// Asks Auth whether it is up (`/auth/v1/health`); needs no sign-in.
    pub fn check_auth(&self, on_done: OnDone<()>) {
        let url = format!("{}/auth/v1/health", self.config.url);
        ping(&*self.transport, url, self.auth_headers(), on_done);
    }

    /// Reads at most one household id as the signed-in user, so the answer comes from the
    /// database and not only from the API in front of it.
    pub fn check_database(&self, access_token: &str, on_done: OnDone<()>) {
        self.rest(
            access_token,
            Method::Get,
            "households",
            &[("select", "id"), ("limit", "1")],
            None,
            Box::new(move |result| on_done(result.map(|_| ()))),
        );
    }

    fn auth_headers(&self) -> Vec<(String, String)> {
        vec![("apikey".to_string(), self.config.anon_key.clone())]
    }

    /// The headers of a JSON request to Auth made without a session.
    fn auth_json_headers(&self) -> Vec<(String, String)> {
        let mut headers = self.auth_headers();
        headers.push(("Content-Type".to_string(), "application/json".to_string()));
        // Legacy anon keys are JWTs and also go as the bearer; publishable keys do not.
        if self.config.anon_key.starts_with("eyJ") {
            headers.push((
                "Authorization".to_string(),
                format!("Bearer {}", self.config.anon_key),
            ));
        }
        headers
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
        match self.table_url(table, query) {
            Ok(url) => self.send_json(access_token, method, url, body, on_done),
            Err(err) => on_done(Err(err)),
        }
    }

    /// Reads `table` as [`Self::rest`] does, leaving the JSON as the server wrote it.
    pub(crate) fn get_bytes(
        &self,
        access_token: &str,
        table: &str,
        query: &[(&str, &str)],
        on_done: OnDone<Vec<u8>>,
    ) {
        match self.table_url(table, query) {
            Ok(url) => self.send(
                access_token,
                Method::Get,
                url,
                None,
                Box::new(move |result| on_done(result.and_then(api_body))),
            ),
            Err(err) => on_done(Err(err)),
        }
    }

    fn table_url(&self, table: &str, query: &[(&str, &str)]) -> Result<String, StorageError> {
        if !is_identifier(table) {
            return Err(StorageError::InvalidRequest(format!(
                "nome de tabela inválido: {table:?}"
            )));
        }
        let mut url = format!("{}/rest/v1/{table}", self.config.url);
        for (index, (key, value)) in query.iter().enumerate() {
            url.push(if index == 0 { '?' } else { '&' });
            percent_encode_into(&mut url, key);
            url.push('=');
            percent_encode_into(&mut url, value);
        }
        Ok(url)
    }

    /// The households the signed-in user belongs to, with their members and pending
    /// invitations.
    pub fn list_households(&self, access_token: &str, on_done: OnDone<Vec<Household>>) {
        self.rest(
            access_token,
            Method::Get,
            "households",
            &[("select", rows::HOUSEHOLD_SELECT), ("order", "created_at")],
            None,
            Box::new(move |result| on_done(result.and_then(rows::decode_households))),
        );
    }

    /// The invitations waiting for the signed-in user's verified e-mail.
    pub fn my_invites(&self, access_token: &str, on_done: OnDone<Vec<PendingInvite>>) {
        self.rpc(
            access_token,
            "my_invites",
            &Value::Object(serde_json::Map::new()),
            Box::new(move |result| on_done(result.and_then(rows::decode_pending_invites))),
        );
    }

    /// The fiscal years the signed-in user can see, with their cycles, newest first.
    pub fn list_years(&self, access_token: &str, on_done: OnDone<Vec<YearSummary>>) {
        self.rest(
            access_token,
            Method::Get,
            "fiscal_years",
            &[("select", rows::YEAR_LIST_SELECT), ("order", "label.desc")],
            None,
            Box::new(move |result| on_done(result.and_then(rows::decode_year_list))),
        );
    }

    /// Fiscal year `id` with its configuration, cycles and records, in one request (so one
    /// consistent snapshot).
    pub fn load_year(&self, access_token: &str, id: FiscalYearId, on_done: OnDone<LoadedYear>) {
        let filter = format!("eq.{id}");
        self.rest(
            access_token,
            Method::Get,
            "fiscal_years",
            &[("select", rows::YEAR_SELECT), ("id", &filter)],
            None,
            Box::new(move |result| on_done(result.and_then(rows::decode_year))),
        );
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
        self.send(
            access_token,
            method,
            url,
            body,
            Box::new(move |result| on_done(result.and_then(parse_api_response))),
        );
    }

    /// Sends a PostgREST request as the signed-in user.
    fn send(
        &self,
        access_token: &str,
        method: Method,
        url: String,
        body: Option<Vec<u8>>,
        on_done: OnDone<HttpResponse>,
    ) {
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
        self.transport.fetch(request, on_done);
    }
}

/// Gets `url` only to learn whether it answers: `Ok` on a 2xx, whatever the body.
pub fn ping(
    transport: &dyn HttpTransport,
    url: String,
    headers: Vec<(String, String)>,
    on_done: OnDone<()>,
) {
    let request = HttpRequest {
        method: Method::Get,
        url,
        headers,
        body: None,
    };
    transport.fetch(
        request,
        Box::new(move |result| {
            on_done(result.and_then(|response| {
                if (200..300).contains(&response.status) {
                    Ok(())
                } else {
                    Err(StorageError::Api {
                        status: response.status,
                        code: None,
                        message: format!("HTTP {}", response.status),
                    })
                }
            }));
        }),
    );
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
        let metadata = parsed.user.user_metadata;
        let dark_theme = metadata
            .as_ref()
            .and_then(|meta| match meta.theme.as_deref() {
                Some("dark") => Some(true),
                Some("light") => Some(false),
                _ => None,
            });
        let font_size = metadata
            .as_ref()
            .and_then(|meta| meta.font_size.as_deref())
            .and_then(FontSize::from_key);
        let display_name = metadata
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
            dark_theme,
            font_size,
            expires_in: parsed.expires_in.unwrap_or(DEFAULT_EXPIRES_IN_SECONDS),
        });
    }
    Err(auth_error(status, body))
}

/// Reads an Auth sign-up response: the session when the account is ready to use, `None` when
/// Auth sent a confirmation e-mail first.
pub fn parse_sign_up_response(
    status: u16,
    body: &str,
    email: &str,
) -> Result<Option<SupabaseSession>, StorageError> {
    if !(200..300).contains(&status) {
        return Err(auth_error(status, body));
    }
    let value: Value = serde_json::from_str(body)
        .map_err(|e| StorageError::InvalidResponse(format!("JSON inválido: {e}")))?;
    if value.get("access_token").is_none() {
        return Ok(None);
    }
    parse_auth_response(status, body, email).map(Some)
}

/// The JSON body of a password request, or why the e-mail and password cannot be sent.
fn credentials(email: &str, password: &str) -> Result<Vec<u8>, StorageError> {
    let email = email.trim();
    if email.is_empty() || password.is_empty() {
        return Err(StorageError::AuthFailed(
            "informe e-mail e senha".to_string(),
        ));
    }
    if email.chars().count() > MAX_EMAIL_CHARS || password.chars().count() > MAX_PASSWORD_CHARS {
        return Err(StorageError::AuthFailed(
            "e-mail ou senha longos demais".to_string(),
        ));
    }
    serde_json::to_vec(&PasswordGrantRequest { email, password })
        .map_err(|err| StorageError::InvalidRequest(err.to_string()))
}

/// An Auth refusal. Only a 4xx other than 429 is a verdict on the credentials (`AuthFailed`);
/// an overloaded or failing server is an `Api` error, so a caller can try again later.
fn auth_error(status: u16, body: &str) -> StorageError {
    let msg = serde_json::from_str::<AuthErrorResponse>(body)
        .ok()
        .and_then(|e| e.error_description.or(e.msg).or(e.message).or(e.error))
        .unwrap_or_else(|| format!("HTTP {status}"));
    if (400..500).contains(&status) && status != 429 {
        StorageError::AuthFailed(msg)
    } else {
        StorageError::Api {
            status,
            code: None,
            message: msg,
        }
    }
}

/// Reads a PostgREST response: its JSON on success (`null` when empty), the error otherwise.
fn parse_api_response(response: HttpResponse) -> Result<Value, StorageError> {
    let body = api_body(response)?;
    if body.iter().all(u8::is_ascii_whitespace) {
        return Ok(Value::Null);
    }
    serde_json::from_slice(&body)
        .map_err(|e| StorageError::InvalidResponse(format!("JSON inválido: {e}")))
}

/// The body of a PostgREST response on success, the error otherwise.
fn api_body(response: HttpResponse) -> Result<Vec<u8>, StorageError> {
    if (200..300).contains(&response.status) {
        return Ok(response.body);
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
pub(crate) fn is_identifier(name: &str) -> bool {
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
