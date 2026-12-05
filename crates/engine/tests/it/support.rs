//! Sessions in known states, and a transport that never touches the network.

use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex};

use oeconomicae_engine::{
    Clock, FixedClock, HttpTransport, SequentialIds, Session, SupabaseClient, SupabaseConfig,
    SupabaseSession, TokenStore,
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

    /// Answers the oldest held request alone with `status` and `body`.
    pub fn answer_first(&self, status: u16, body: &str) {
        let mut held = self.held.lock().unwrap();
        let on_done = held.remove(0);
        drop(held);
        on_done(Ok(HttpResponse {
            status,
            body: body.as_bytes().to_vec(),
        }));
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

pub const SESSION_JSON: &str = r#"{"access_token":"tok","refresh_token":"ref","user":{"id":"00000000-0000-0000-0000-0000000000a1","email":"ana@example.test","user_metadata":{"name":"Ana"}}}"#;

pub const PROJECT_URL: &str = "https://demo.supabase.test";

/// An Auth answer with these tokens, valid for an hour.
pub fn session_json(access: &str, refresh: &str) -> String {
    format!(
        r#"{{"access_token":"{access}","refresh_token":"{refresh}","expires_in":3600,"user":{{"id":"00000000-0000-0000-0000-0000000000a1","email":"ana@example.test"}}}}"#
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

    fn utc_offset_seconds(&self, _at: oeconomicae_time::Timestamp) -> i32 {
        -3 * 3600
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
    Session::new(clock(), Arc::new(SequentialIds::default()), None)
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
    Session::new(
        clock,
        Arc::new(SequentialIds::default()),
        Some(SupabaseClient::new(config, transport)),
    )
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
            dark_theme: None,
            font_size: None,
            expires_in: 3600,
        })
        .unwrap();
    session
}

pub const HOUSEHOLD: &str = "00000000-0000-0000-0000-000000000009";
/// The Auth id of the user `session_json` signs in (Ana), and of Bia, the other member.
pub const ANA: &str = "00000000-0000-0000-0000-0000000000a1";
pub const BIA: &str = "00000000-0000-0000-0000-0000000000b1";
pub const INVITE: &str = "00000000-0000-0000-0000-0000000000c1";

/// The household listing: Ana with `role` (the other of Ana and Bia owns it when Ana is a
/// member), and one pending invitation.
pub fn households(role: &str) -> String {
    let (ana, bia) = if role == "owner" {
        ("owner", "member")
    } else {
        ("member", "owner")
    };
    serde_json::json!([{
        "id": HOUSEHOLD, "name": "Casa",
        "household_members": [
            {"user_id": ANA, "role": ana, "email": "ana@example.test",
             "created_at": "2026-12-01T10:00:00+00:00"},
            {"user_id": BIA, "role": bia, "email": "bia@example.test",
             "created_at": "2026-12-02T10:00:00+00:00"},
        ],
        "household_invites": [
            {"id": INVITE, "email": "caio@example.test", "created_at": "2026-12-03T10:00:00+00:00"},
        ],
    }])
    .to_string()
}
pub const YEAR_2027: &str = "00000000-0000-0000-0000-000000002027";
pub const YEAR_2026: &str = "00000000-0000-0000-0000-000000002026";
pub const CHECKING: &str = "00000000-0000-0000-0000-000000000010";
pub const PRINCIPAL: &str = "00000000-0000-0000-0000-000000000020";

/// Fiscal year 2027 (24-Dez-2026 to 24-Feb-2027, two cycles) in `state`, with one checking
/// account and, when `with_section`, the Principal section.
pub fn year_2027(state: &str, with_section: bool) -> String {
    let sections = if with_section {
        serde_json::json!([{
            "id": PRINCIPAL, "name": "Principal", "position": 0, "display": "principal_rows",
            "direction": "both", "means_account_id": CHECKING, "settlement": "on_execute",
            "budget": null, "installments_allowed": false,
        }])
    } else {
        serde_json::json!([])
    };
    serde_json::json!([{
        "id": YEAR_2027, "household_id": HOUSEHOLD, "label": 2027, "state": state,
        "cycles": [
            {"id": "00000000-0000-0000-0000-000000000002", "start_date": "2026-12-24", "end_date": "2027-01-27"},
            {"id": "00000000-0000-0000-0000-000000000003", "start_date": "2027-01-28", "end_date": "2027-02-24"},
        ],
        "money_accounts": [{
            "id": CHECKING, "name": "Conta", "kind": "checking", "closing_day": null,
            "due_day": null, "paid_from_account_id": null, "opening_balance": "1500.00",
        }],
        "sections": sections,
        "recurring_templates": [], "budgets": [], "statements": [], "installment_plans": [],
        "entries": [], "transfers": [], "adjustments": [],
    }])
    .to_string()
}

/// The year list: 2026 (operating, the calendar year before) and 2027 in `state`.
pub fn years_list(state: &str) -> String {
    serde_json::json!([
        {"id": YEAR_2027, "household_id": HOUSEHOLD, "label": 2027, "state": state,
         "cycles": [{"start_date": "2026-12-24", "end_date": "2027-01-27"},
                    {"start_date": "2027-01-28", "end_date": "2027-02-24"}]},
        {"id": YEAR_2026, "household_id": HOUSEHOLD, "label": 2026, "state": "operating",
         "cycles": [{"start_date": "2025-12-24", "end_date": "2026-12-23"}]},
    ])
    .to_string()
}

/// Signed in as the owner with fiscal year 2027 (`year_json`) loaded; every later request is
/// held.
pub fn with_year(state: &str, year_json: &str) -> (Session, Arc<FakeTransport>) {
    with_year_as("owner", state, year_json)
}

/// As `with_year`, signed in with `role` in the household.
pub fn with_year_as(role: &str, state: &str, year_json: &str) -> (Session, Arc<FakeTransport>) {
    let transport = FakeTransport::holding();
    let mut session = configured(transport.clone());
    session
        .dispatch(
            "auth.signIn",
            &serde_json::json!({"email": "ana@example.test", "password": "segredo"}),
        )
        .unwrap();
    transport.answer(200, &session_json("tok", "ref"));
    session.poll();
    transport.answer(200, &households(role));
    session.poll();
    transport.answer(200, &years_list(state));
    session.poll();
    transport.answer(200, year_json);
    session.poll();
    assert_eq!(session.overview().fiscal_year, Some(2027));
    transport.sent.lock().unwrap().clear();
    (session, transport)
}

/// Signed in with fiscal year 2027 configuring, its checking account and Principal section.
pub fn configuring() -> Session {
    with_year("configuring", &year_2027("configuring", true)).0
}

/// Signed in with fiscal year 2027 operating, its checking account and Principal section.
pub fn operating() -> Session {
    with_year("operating", &year_2027("operating", true)).0
}
