//! Configures a fiscal year through the engine's commands against the local Supabase stack, as
//! the configuration screens will: a new synthetic user creates the household and fiscal year
//! 2027, adds accounts, sections and a template, starts the year, then copies it to 2028.
//!
//! ```sh
//! eval "$(supabase status -o env | grep -E '^(API_URL|PUBLISHABLE_KEY)=')"
//! API_URL=$API_URL PUBLISHABLE_KEY=$PUBLISHABLE_KEY cargo run -p oeconomicae-engine --example configure_year
//! ```
//!
//! Refuses any URL that is not on this machine, so it never writes to a real project.

use std::env;
use std::error::Error;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use oeconomicae_engine::{
    FixedClock, IdSource, Session, SessionEvent, SupabaseClient, SupabaseConfig, Value, json,
};
use oeconomicae_storage::{HttpRequest, Method, platform_transport};
use oeconomicae_time::CivilDate;

type Res<T> = Result<T, Box<dyn Error>>;

/// Ids unique to this run: the time it started, then a counter.
#[derive(Debug)]
struct RunIds(u128, AtomicU64);

impl IdSource for RunIds {
    fn new_id(&self) -> Result<uuid::Uuid, String> {
        let n = self.1.fetch_add(1, Ordering::Relaxed);
        Ok(uuid::Uuid::from_u128((self.0 << 32) | u128::from(n)))
    }
}

/// Polls until nothing is on its way and returns the events seen.
fn settle(session: &mut Session) -> Res<Vec<SessionEvent>> {
    let deadline = Instant::now() + Duration::from_secs(30);
    let mut events = Vec::new();
    loop {
        events.extend(session.poll());
        if !session.is_busy() {
            return Ok(events);
        }
        if Instant::now() > deadline {
            return Err("timed out".into());
        }
        thread::sleep(Duration::from_millis(20));
    }
}

/// Runs a command, waits for it and fails on a refused save.
fn run(session: &mut Session, id: &str, params: Value) -> Res<Value> {
    let result = session.dispatch(id, &params)?;
    let events = settle(session)?;
    if let Some(SessionEvent::SaveFailed(err)) = events
        .iter()
        .find(|e| matches!(e, SessionEvent::SaveFailed(_)))
    {
        return Err(format!("{id}: {err}").into());
    }
    println!("{id}: {events:?}");
    Ok(result)
}

fn main() -> Res<()> {
    let url = env::var("API_URL")?;
    let key = env::var("PUBLISHABLE_KEY")?;
    let host = url
        .trim_start_matches("http://")
        .split([':', '/'])
        .next()
        .unwrap_or_default();
    if !matches!(host, "127.0.0.1" | "localhost") {
        return Err(format!("only the local stack, not {url}").into());
    }
    let config = SupabaseConfig {
        url: url.trim_end_matches('/').to_string(),
        anon_key: key.clone(),
    };
    let transport = platform_transport();

    let stamp = SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis();
    let email = format!("config-{stamp}@example.test");
    let password = format!("pw-{stamp}-local");
    let (tx, rx) = mpsc::channel();
    transport.fetch(
        HttpRequest {
            method: Method::Post,
            url: format!("{}/auth/v1/signup", config.url),
            headers: vec![
                ("apikey".to_string(), key),
                ("Content-Type".to_string(), "application/json".to_string()),
            ],
            body: Some(serde_json::to_vec(
                &json!({"email": email, "password": password}),
            )?),
        },
        Box::new(move |result| {
            let _ = tx.send(result);
        }),
    );
    rx.recv_timeout(Duration::from_secs(30))??;

    let mut session = Session::new(
        Arc::new(FixedClock(CivilDate::new(2027, 1, 10)?)),
        Arc::new(RunIds(stamp, AtomicU64::new(1))),
        Some(SupabaseClient::new(config, transport)),
    );
    run(
        &mut session,
        "auth.signIn",
        json!({"email": email, "password": password}),
    )?;
    run(
        &mut session,
        "household.create",
        json!({"name": "Casa sintética"}),
    )?;
    run(
        &mut session,
        "year.create",
        json!({"label": 2027, "cycles": [
            {"start": "2026-12-24", "end": "2027-01-27"},
            {"start": "2027-01-28", "end": "2027-02-24"},
        ]}),
    )?;
    let checking = run(
        &mut session,
        "account.save",
        json!({"name": "Conta corrente", "kind": "checking", "openingBalance": "1500.00"}),
    )?;
    let checking = checking["id"].as_str().unwrap_or_default().to_string();
    let card = run(
        &mut session,
        "account.save",
        json!({"name": "Cartão", "kind": "card", "closingDay": 3, "dueDay": 10,
               "paidFrom": checking, "openingBalance": "0.00"}),
    )?;
    let card = card["id"].as_str().unwrap_or_default().to_string();
    // Renamed in place.
    run(
        &mut session,
        "account.save",
        json!({"id": checking, "name": "Conta principal", "kind": "checking",
               "openingBalance": "1234.56"}),
    )?;
    let principal = run(
        &mut session,
        "section.save",
        json!({"name": "Principal", "order": 0, "display": "principalRows", "direction": "both",
               "means": checking, "settlement": "onExecute", "installmentsAllowed": false}),
    )?;
    let principal = principal["id"].as_str().unwrap_or_default().to_string();
    run(
        &mut session,
        "section.save",
        json!({"name": "Crédito", "order": 1, "display": "subsheet", "direction": "out",
               "means": card, "settlement": "onStatementPayment", "budget": "900.00",
               "installmentsAllowed": true}),
    )?;
    run(
        &mut session,
        "template.save",
        json!({"section": principal, "description": "Salário", "flow": "in",
               "estimated": "5000.00"}),
    )?;
    run(
        &mut session,
        "year.setCycles",
        json!({"cycles": [{"start": "2026-12-24", "end": "2027-01-23"},
                          {"start": "2027-01-24", "end": "2027-02-24"}]}),
    )?;
    run(&mut session, "year.start", json!({}))?;
    if session
        .dispatch("account.remove", &json!({"id": card}))
        .is_ok()
    {
        return Err("an operating year's configuration changed".into());
    }
    run(
        &mut session,
        "year.copyToNext",
        json!({"label": 2028, "cycles": [{"start": "2027-02-25", "end": "2027-03-31"}]}),
    )?;

    let overview = session.overview();
    let year = session.fiscal_year().ok_or("no year loaded")?;
    println!(
        "now showing {:?} ({:?}): {} accounts, {} sections, {} templates; {} years listed",
        overview.fiscal_year,
        overview.year_state,
        year.config().accounts.len(),
        year.config().sections.len(),
        year.config().templates.len(),
        session.years().len(),
    );
    if overview.fiscal_year != Some(2028) || year.config().templates.len() != 1 {
        return Err("the copy is not what was configured".into());
    }
    Ok(())
}
