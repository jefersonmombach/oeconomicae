//! Sessions in known states, and a transport that never touches the network.

use std::sync::{Arc, Mutex};

use oeconomicae_engine::{
    FixedClock, HttpTransport, Session, SupabaseClient, SupabaseConfig, SupabaseSession,
};
use oeconomicae_storage::{HttpRequest, HttpResponse, OnDone};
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
    let config = SupabaseConfig {
        url: "https://demo.supabase.test".to_string(),
        anon_key: "sb_publishable_test".to_string(),
    };
    Session::new(clock(), Some(SupabaseClient::new(config, transport)))
}

pub fn signed_in() -> Session {
    let mut session = configured(FakeTransport::replying(500, ""));
    session.load_demo().unwrap();
    session.set_supabase_session(SupabaseSession {
        access_token: "tok".to_string(),
        refresh_token: "ref".to_string(),
        user_id: "uid".to_string(),
        email: "user@example.com".to_string(),
        display_name: None,
    });
    session
}
