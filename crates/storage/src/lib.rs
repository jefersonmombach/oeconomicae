#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unimplemented,
    clippy::todo,
    clippy::unreachable
)]

//! The boundary to Supabase: configuration, a non-blocking HTTP transport for every platform
//! (`http`), the Auth, PostgREST and RPC client on top of it (`client`), and where the sign-in
//! is remembered between runs (`token_store`). `backup` writes the database as an SQL script.

mod backup;
mod client;
pub mod http;
mod rows;
mod token_store;

use std::collections::HashMap;
use std::fmt;
use std::fs;
use std::path::Path;

pub use client::{
    FontSize, MAX_REFRESH_TOKEN_CHARS, SupabaseClient, SupabaseSession, parse_auth_response,
    parse_sign_up_response, ping,
};
pub use http::{HttpRequest, HttpResponse, HttpTransport, Method, OnDone, platform_transport};
pub use rows::{
    EntryAuthorship, Household, Invite, LoadedYear, Member, MemberRole, PendingInvite, RowWriter,
    YearSummary, year_row,
};
#[cfg(target_arch = "wasm32")]
pub use token_store::BrowserTokenStore;
#[cfg(not(target_arch = "wasm32"))]
pub use token_store::FileTokenStore;
pub use token_store::{MAX_TOKEN_STORE_BYTES, TokenStore};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StorageError {
    Io(String),
    InvalidConfig(String),
    AuthFailed(String),
    Network(String),
    InvalidResponse(String),
    /// The request could not be built (bad table or function name, unencodable body).
    InvalidRequest(String),
    /// PostgREST refused the request: HTTP status, PostgreSQL error code, message.
    Api {
        status: u16,
        code: Option<String>,
        message: String,
    },
}

impl fmt::Display for StorageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(msg) => write!(f, "erro de leitura/escrita: {msg}"),
            Self::InvalidConfig(msg) => write!(f, "configuração inválida: {msg}"),
            Self::AuthFailed(msg) => write!(f, "falha na autenticação: {msg}"),
            Self::Network(msg) => write!(f, "erro de conexão com Supabase: {msg}"),
            Self::InvalidResponse(msg) => write!(f, "resposta inesperada do Supabase: {msg}"),
            Self::InvalidRequest(msg) => write!(f, "requisição inválida: {msg}"),
            Self::Api { message, .. } => write!(f, "{message}"),
        }
    }
}

impl std::error::Error for StorageError {}

/// Runtime configuration loaded from a `.properties` file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SupabaseConfig {
    pub url: String,
    pub anon_key: String,
}

impl SupabaseConfig {
    pub fn from_properties_file(path: &Path) -> Result<Self, StorageError> {
        let content = fs::read_to_string(path).map_err(|e| {
            StorageError::Io(format!("não foi possível ler '{}': {e}", path.display()))
        })?;
        Self::from_properties_str(&content)
    }

    pub fn from_properties_str(input: &str) -> Result<Self, StorageError> {
        let mut map = HashMap::new();
        for (idx, raw_line) in input.lines().enumerate() {
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with('#') || line.starts_with('!') {
                continue;
            }
            let Some((raw_key, raw_val)) = line.split_once('=').or_else(|| line.split_once(':'))
            else {
                return Err(StorageError::InvalidConfig(format!(
                    "linha {} sem separador '=' ou ':'",
                    idx + 1
                )));
            };
            let key = raw_key.trim();
            let val = raw_val.trim();
            if key.is_empty() {
                return Err(StorageError::InvalidConfig(format!(
                    "chave vazia na linha {}",
                    idx + 1
                )));
            }
            map.insert(key.to_string(), val.to_string());
        }

        let url = map
            .remove("supabase.url")
            .filter(|v| !v.is_empty())
            .ok_or_else(|| {
                StorageError::InvalidConfig("chave obrigatória 'supabase.url' ausente".to_string())
            })?;

        if !url.starts_with("https://") && !url.starts_with("http://") {
            return Err(StorageError::InvalidConfig(
                "'supabase.url' deve começar com https:// ou http://".to_string(),
            ));
        }

        let anon_key = map
            .remove("supabase.anon_key")
            .filter(|v| !v.is_empty())
            .ok_or_else(|| {
                StorageError::InvalidConfig(
                    "chave obrigatória 'supabase.anon_key' ausente".to_string(),
                )
            })?;

        Ok(Self {
            url: url.trim_end_matches('/').to_string(),
            anon_key,
        })
    }

    /// Reads the settings from the answer to a request for the `.properties` file, as the web app
    /// fetches it from beside its page. `None` when the server has no such file: a 404, or a page
    /// in its place (servers that answer every path with the app's page).
    pub fn from_http_response(response: &HttpResponse) -> Result<Option<Self>, StorageError> {
        if response.status == 404 {
            return Ok(None);
        }
        if !(200..300).contains(&response.status) {
            return Err(StorageError::InvalidConfig(format!(
                "o servidor respondeu HTTP {} ao pedir as configurações do Supabase",
                response.status
            )));
        }
        let text = std::str::from_utf8(&response.body).map_err(|_| {
            StorageError::InvalidConfig("as configurações do Supabase não são texto UTF-8".into())
        })?;
        if text.trim_start().starts_with('<') {
            return Ok(None);
        }
        Self::from_properties_str(text).map(Some)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_valid_properties_and_strips_trailing_slash() {
        let raw = "\
# Supabase config
supabase.url = https://abcxyz.supabase.co/
supabase.anon_key = eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.test
";
        let cfg = SupabaseConfig::from_properties_str(raw).unwrap();
        assert_eq!(cfg.url, "https://abcxyz.supabase.co");
        assert_eq!(cfg.anon_key, "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.test");
    }

    #[test]
    fn rejects_missing_or_invalid_properties() {
        assert!(SupabaseConfig::from_properties_str("supabase.url=https://a.co").is_err());
        assert!(
            SupabaseConfig::from_properties_str("supabase.url=ftp://a.co\nsupabase.anon_key=abc")
                .is_err()
        );
        assert!(SupabaseConfig::from_properties_str("invalid line without separator").is_err());
    }

    #[test]
    fn parses_supabase_auth_success_and_error() {
        let ok_json = r#"{
            "access_token": "tok_123",
            "refresh_token": "ref_456",
            "user": {
                "id": "u-1",
                "email": "user@example.com",
                "user_metadata": { "display_name": "Maria Silva" }
            }
        }"#;
        let session = parse_auth_response(200, ok_json, "fallback@example.com").unwrap();
        assert_eq!(session.user_id, "u-1");
        assert_eq!(session.email, "user@example.com");
        assert_eq!(session.display_name.as_deref(), Some("Maria Silva"));
        // No theme chosen yet; a chosen one comes back from the profile.
        assert_eq!(session.dark_theme, None);
        let dark = ok_json.replace(r#""display_name""#, r#""theme": "dark", "display_name""#);
        assert_eq!(
            parse_auth_response(200, &dark, "").unwrap().dark_theme,
            Some(true)
        );
        let odd = ok_json.replace(r#""display_name""#, r#""theme": "sepia", "display_name""#);
        assert_eq!(parse_auth_response(200, &odd, "").unwrap().dark_theme, None);
        // The font size likewise: none until chosen, an unknown one ignored.
        assert_eq!(session.font_size, None);
        let large = ok_json.replace(
            r#""display_name""#,
            r#""font_size": "extra_large", "display_name""#,
        );
        assert_eq!(
            parse_auth_response(200, &large, "").unwrap().font_size,
            Some(FontSize::ExtraLarge)
        );
        let huge = ok_json.replace(
            r#""display_name""#,
            r#""font_size": "huge", "display_name""#,
        );
        assert_eq!(parse_auth_response(200, &huge, "").unwrap().font_size, None);
        // Without `expires_in`, Supabase's default lifetime.
        assert_eq!(session.expires_in, 3600);
        let short = ok_json.replace(r#""refresh_token""#, r#""expires_in": 90, "refresh_token""#);
        assert_eq!(parse_auth_response(200, &short, "").unwrap().expires_in, 90);

        let err_json =
            r#"{"error":"invalid_grant","error_description":"Invalid login credentials"}"#;
        let err = parse_auth_response(400, err_json, "user@example.com").unwrap_err();
        assert_eq!(
            err,
            StorageError::AuthFailed("Invalid login credentials".to_string())
        );
    }

    #[test]
    fn a_failing_auth_server_is_not_a_verdict_on_the_credentials() {
        for status in [429, 500, 502, 503] {
            let err = parse_auth_response(status, "upstream down", "a@b.test").unwrap_err();
            assert!(
                matches!(err, StorageError::Api { status: s, .. } if s == status),
                "{status}: {err:?}"
            );
        }
        assert!(matches!(
            parse_auth_response(401, "{}", "a@b.test"),
            Err(StorageError::AuthFailed(_))
        ));
    }
}
