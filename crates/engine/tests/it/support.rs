//! Sessions in known states, and a transport that never touches the network.

use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex};

use oeconomicae_engine::{
    Clock, FixedClock, HttpTransport, Session, SupabaseClient, SupabaseConfig, SupabaseSession,
    TokenStore,
};
use oeconomicae_storage::{HttpRequest, HttpResponse, OnDone, StorageError};
use oeconomicae_time::CivilDate;

/// Records requests. With a reply it answers at once; without one it holds the callback, like
/// a request still in flight, until `answer` is called.
#[derive(Default)]
pub struct FakeTransport {
    pub sent: Mutex<Vec<HttpRequest>>,
    reply: Option<HttpResponse>,
    held: Mutex<Vec<OnDone<HttpResponse>>>,
}

impl std::fmt::Debug for FakeTransport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("FakeTransport")
    }
}

impl FakeTransport {
    pub fn replying(status: u16, body: &str) -> Arc<Self> {
        Arc::new(Self {
            reply: Some(HttpResponse {
                status,
                body: body.as_bytes().to_vec(),
            }),
            ..Self::default()
        })
    }

    pub fn holding() -> Arc<Self> {
        Arc::new(Self::default())
    }

    /// Answers every held request with `status` and `body`.
    pub fn answer(&self, status: u16, body: &str) {
        let held: Vec<_> = self.held.lock().unwrap().drain(..).collect();
        for on_done in held {
            on_done(Ok(HttpResponse {
                status,
                body: body.as_bytes().to_vec(),
            }));
        }
    }
}

impl HttpTransport for FakeTransport {
    fn fetch(&self, request: HttpRequest, on_done: OnDone<HttpResponse>) {
        self.sent.lock().unwrap().push(request);
        match &self.reply {
            Some(reply) => on_done(Ok(reply.clone())),
            None => self.held.lock().unwrap().push(on_done),
        }
    }
}

pub const SESSION_JSON: &str = r#"{"access_token":"tok","refresh_token":"ref","user":{"id":"u-1","email":"ana@example.test","user_metadata":{"name":"Ana"}}}"#;

pub const PROJECT_URL: &str = "https://demo.supabase.test";

/// An Auth answer with these tokens, valid for an hour.
pub fn session_json(access: &str, refresh: &str) -> String {
    format!(
        r#"{{"access_token":"{access}","refresh_token":"{refresh}","expires_in":3600,"user":{{"id":"u-1","email":"ana@example.test"}}}}"#
    )
}

/// A clock that moves only when told.
#[derive(Debug)]
pub struct ManualClock(AtomicI64);

impl ManualClock {
    pub fn at(seconds: i64) -> Arc<Self> {
        Arc::new(Self(AtomicI64::new(seconds)))
    }

    pub fn advance(&self, seconds: i64) {
        self.0.fetch_add(seconds, Ordering::SeqCst);
    }
}

impl Clock for ManualClock {
    fn today(&self) -> CivilDate {
        CivilDate::new(2027, 1, 10).unwrap()
    }

    fn now_unix_seconds(&self) -> i64 {
        self.0.load(Ordering::SeqCst)
    }
}

/// Keeps the saved value in memory; `failing` refuses every save.
#[derive(Debug, Default)]
pub struct MemoryStore {
    pub value: Mutex<Option<String>>,
    pub failing: bool,
}

impl MemoryStore {
    pub fn holding(value: &str) -> Arc<Self> {
        Arc::new(Self {
            value: Mutex::new(Some(value.to_string())),
            failing: false,
        })
    }

    /// The refresh token saved for `PROJECT_URL`, if any.
    pub fn saved_token(&self) -> Option<String> {
        let value: serde_json::Value =
            serde_json::from_str(self.value.lock().unwrap().as_deref()?).unwrap();
        assert_eq!(value["url"], PROJECT_URL);
        value["refresh_token"].as_str().map(str::to_string)
    }
}

impl TokenStore for MemoryStore {
    fn load(&self) -> Result<Option<String>, StorageError> {
        Ok(self.value.lock().unwrap().clone())
    }

    fn save(&self, value: &str) -> Result<(), StorageError> {
        if self.failing {
            return Err(StorageError::Io("disco cheio".to_string()));
        }
        *self.value.lock().unwrap() = Some(value.to_string());
        Ok(())
    }

    fn clear(&self) -> Result<(), StorageError> {
        *self.value.lock().unwrap() = None;
        Ok(())
    }
}

fn clock() -> Arc<FixedClock> {
    Arc::new(FixedClock(CivilDate::new(2027, 1, 10).unwrap()))
}

pub fn empty() -> Session {
    Session::new(clock(), None)
}

pub fn with_demo() -> Session {
    let mut session = empty();
    session.load_demo().unwrap();
    session
}

/// Configured for a Supabase project reached through `transport`, not signed in.
pub fn configured(transport: Arc<FakeTransport>) -> Session {
    configured_at(transport, clock())
}

/// Configured as `configured`, with `clock`.
pub fn configured_at(transport: Arc<FakeTransport>, clock: Arc<dyn Clock>) -> Session {
    let config = SupabaseConfig {
        url: PROJECT_URL.to_string(),
        anon_key: "sb_publishable_test".to_string(),
    };
    Session::new(clock, Some(SupabaseClient::new(config, transport)))
}

pub fn signed_in() -> Session {
    let mut session = configured(FakeTransport::replying(500, ""));
    session.load_demo().unwrap();
    session
        .set_supabase_session(SupabaseSession {
            access_token: "tok".to_string(),
            refresh_token: "ref".to_string(),
            user_id: "uid".to_string(),
            email: "user@example.com".to_string(),
            display_name: None,
            expires_in: 3600,
        })
        .unwrap();
    session
}
