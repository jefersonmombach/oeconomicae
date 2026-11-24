#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unimplemented,
    clippy::todo,
    clippy::unreachable
)]

use std::collections::HashMap;
use std::fmt;
use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StorageError {
    Io(String),
    InvalidConfig(String),
    AuthFailed(String),
    Network(String),
    InvalidResponse(String),
}

impl fmt::Display for StorageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(msg) => write!(f, "erro de leitura/escrita: {msg}"),
            Self::InvalidConfig(msg) => write!(f, "configuração inválida: {msg}"),
            Self::AuthFailed(msg) => write!(f, "falha na autenticação: {msg}"),
            Self::Network(msg) => write!(f, "erro de conexão com Supabase: {msg}"),
            Self::InvalidResponse(msg) => write!(f, "resposta inesperada do Supabase: {msg}"),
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
}

/// Authenticated Supabase user session returned by GoTrue.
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

/// Pure-Rust Supabase Auth client (GoTrue password grant).
#[derive(Debug, Clone)]
pub struct SupabaseAuthClient {
    config: SupabaseConfig,
}

impl SupabaseAuthClient {
    pub const fn new(config: SupabaseConfig) -> Self {
        Self { config }
    }

    pub fn config(&self) -> &SupabaseConfig {
        &self.config
    }

    pub fn sign_in_with_password(
        &self,
        email: &str,
        password: &str,
    ) -> Result<SupabaseSession, StorageError> {
        let email = email.trim();
        if email.is_empty() || password.is_empty() {
            return Err(StorageError::AuthFailed(
                "informe e-mail e senha".to_string(),
            ));
        }
        self.sign_in_native(email, password)
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn sign_in_native(&self, email: &str, password: &str) -> Result<SupabaseSession, StorageError> {
        let endpoint = format!("{}/auth/v1/token?grant_type=password", self.config.url);
        let body = serde_json::to_string(&PasswordGrantRequest { email, password })
            .map_err(|e| StorageError::InvalidResponse(e.to_string()))?;

        let agent = build_http_agent();

        let mut req = agent
            .post(&endpoint)
            .header("apikey", &self.config.anon_key)
            .header("Content-Type", "application/json");
        if self.config.anon_key.starts_with("eyJ") {
            req = req.header("Authorization", &format!("Bearer {}", self.config.anon_key));
        }

        let mut response = req
            .send(body.as_bytes())
            .map_err(|e| StorageError::Network(e.to_string()))?;

        let status = response.status().as_u16();
        let text = response
            .body_mut()
            .read_to_string()
            .map_err(|e| StorageError::InvalidResponse(e.to_string()))?;

        parse_auth_response(status, &text, email)
    }

    #[cfg(target_arch = "wasm32")]
    fn sign_in_native(
        &self,
        _email: &str,
        _password: &str,
    ) -> Result<SupabaseSession, StorageError> {
        Err(StorageError::Network(
            "autenticação síncrona não suportada em wasm32; use transporte assíncrono do navegador"
                .to_string(),
        ))
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn build_http_agent() -> ureq::Agent {
    let tls_config = ureq::tls::TlsConfig::builder()
        .root_certs(ureq::tls::RootCerts::PlatformVerifier)
        .build();
    ureq::Agent::config_builder()
        .tls_config(tls_config)
        .http_status_as_error(false)
        .build()
        .new_agent()
}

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

        let err_json =
            r#"{"error":"invalid_grant","error_description":"Invalid login credentials"}"#;
        let err = parse_auth_response(400, err_json, "user@example.com").unwrap_err();
        assert_eq!(
            err,
            StorageError::AuthFailed("Invalid login credentials".to_string())
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn http_agent_uses_platform_verifier_without_panicking() {
        let agent = build_http_agent();
        // Regression test: previously panicked with "WebPki is disabled" when establishing TLS.
        let err = agent.get("https://127.0.0.1:1/").call().unwrap_err();
        assert!(!err.to_string().is_empty());
    }
}
