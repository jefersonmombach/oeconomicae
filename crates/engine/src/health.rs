//! The health of the services the app depends on: whether each one answers and how fast. The
//! checks are kept in memory only, since the app opened.

use std::collections::VecDeque;
use std::sync::Arc;

use oeconomicae_storage::{HttpTransport, OnDone, StorageError, ping};
use oeconomicae_time::Timestamp;
use serde_json::Value;

use crate::commands::{CommandSpec, no_params};
use crate::{Completion, EngineError, Session};

/// How often the checks are repeated while someone watches them.
pub const HEALTH_INTERVAL_SECONDS: u64 = 60;

/// How many checks of each service are kept: the last hour of watching.
const MAX_CHECKS: usize = 60;

/// An answer that takes longer than this is slow: a wait the user notices on every action.
const SLOW_MILLIS: u64 = 2_000;

/// Longest failure text kept.
const MAX_FAILURE_CHARS: usize = 200;

pub fn specs() -> Vec<CommandSpec> {
    vec![CommandSpec {
        id: "health.check",
        label: "Verificar agora",
        menu: &[],
        shortcut: None,
        params: "{}",
        enabled: can_check,
        run: check,
    }]
}

/// A service the app needs to work.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Service {
    /// The web server the app's page and program come from.
    Site,
    /// Supabase Auth: sign-in and its renewal.
    Auth,
    /// Supabase's API and the database behind it.
    Database,
}

impl Service {
    pub const ALL: [Self; 3] = [Self::Site, Self::Auth, Self::Database];
}

/// One question to a service.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Check {
    /// When the outcome was known.
    pub at: Timestamp,
    /// How long the answer took, or the failure to show.
    pub millis: u64,
    /// Why it failed; `None` when the service answered well.
    pub failure: Option<String>,
}

/// How a service is, by its last check.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Condition {
    Unknown,
    Good,
    Slow,
    Failing,
}

/// The checks of one service, oldest first.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ServiceHealth {
    checks: VecDeque<Check>,
    checking: bool,
}

impl ServiceHealth {
    pub fn checks(&self) -> impl DoubleEndedIterator<Item = &Check> + ExactSizeIterator {
        self.checks.iter()
    }

    pub fn last(&self) -> Option<&Check> {
        self.checks.back()
    }

    pub fn condition(&self) -> Condition {
        match self.last() {
            None => Condition::Unknown,
            Some(check) if check.failure.is_some() => Condition::Failing,
            Some(check) if check.millis > SLOW_MILLIS => Condition::Slow,
            Some(_) => Condition::Good,
        }
    }

    /// How many of the checks were answered well.
    pub fn answered(&self) -> usize {
        self.answer_times().count()
    }

    /// The average time of the checks answered well, in milliseconds.
    pub fn average_millis(&self) -> Option<u64> {
        let total = self.answer_times().fold(0_u64, u64::saturating_add);
        total.checked_div(u64::try_from(self.answered()).ok()?)
    }

    /// The longest time of a check answered well, in milliseconds.
    pub fn slowest_millis(&self) -> Option<u64> {
        self.answer_times().max()
    }

    /// Failures are left out: how long one takes to show says nothing about speed.
    fn answer_times(&self) -> impl Iterator<Item = u64> {
        self.checks
            .iter()
            .filter(|check| check.failure.is_none())
            .map(|check| check.millis)
    }
}

/// The site to check and the checks of every service.
#[derive(Debug, Default)]
pub(crate) struct Health {
    /// How to reach the site, and its address; `None` when the app did not come from one.
    site: Option<(Arc<dyn HttpTransport>, String)>,
    /// When the last round of checks started (Unix seconds).
    started_at: Option<i64>,
    site_health: ServiceHealth,
    auth: ServiceHealth,
    database: ServiceHealth,
}

impl Health {
    const fn of(&self, service: Service) -> &ServiceHealth {
        match service {
            Service::Site => &self.site_health,
            Service::Auth => &self.auth,
            Service::Database => &self.database,
        }
    }

    const fn of_mut(&mut self, service: Service) -> &mut ServiceHealth {
        match service {
            Service::Site => &mut self.site_health,
            Service::Auth => &mut self.auth,
            Service::Database => &mut self.database,
        }
    }

    pub(crate) fn is_checking(&self) -> bool {
        Service::ALL
            .into_iter()
            .any(|service| self.of(service).checking)
    }

    pub(crate) fn record(&mut self, service: Service, check: Check) {
        let health = self.of_mut(service);
        health.checking = false;
        if health.checks.len() >= MAX_CHECKS {
            health.checks.pop_front();
        }
        health.checks.push_back(check);
    }
}

impl Session {
    /// Checks the web server at `url` too, reached through `transport`.
    pub fn set_site(&mut self, transport: Arc<dyn HttpTransport>, url: String) {
        self.health.site = Some((transport, url));
    }

    pub const fn service_health(&self, service: Service) -> &ServiceHealth {
        self.health.of(service)
    }

    /// Why `service` cannot be checked now, if it cannot.
    pub fn unchecked_reason(&self, service: Service) -> Option<&'static str> {
        match service {
            Service::Site if self.health.site.is_none() => Some("só na versão web"),
            Service::Auth | Service::Database if self.supabase.is_none() => {
                Some("Supabase não configurado")
            }
            Service::Database if self.supabase_session.is_none() => {
                Some("verificado depois de entrar")
            }
            _ => None,
        }
    }

    /// Seconds until the next round of checks is due: none left when a service was never
    /// checked.
    pub fn seconds_until_health_check(&self) -> u64 {
        let never_checked = Service::ALL.into_iter().any(|service| {
            self.unchecked_reason(service).is_none()
                && self.service_health(service).last().is_none()
        });
        let Some(started) = self.health.started_at.filter(|_| !never_checked) else {
            return 0;
        };
        let elapsed = self.clock.now_unix_seconds().saturating_sub(started);
        // A clock set back does not put the next round further away than one interval.
        HEALTH_INTERVAL_SECONDS.saturating_sub(u64::try_from(elapsed).unwrap_or(0))
    }

    /// Starts timing a check of `service`; the callback delivers its outcome to `poll`.
    fn time_check(&mut self, service: Service) -> OnDone<()> {
        self.health.of_mut(service).checking = true;
        let clock = Arc::clone(&self.clock);
        let inbox = self.inbox_tx.clone();
        let started = clock.now_unix_millis();
        Box::new(move |result| {
            // Timed here, when the answer arrives, and not when the UI gets to read it.
            let now = clock.now_unix_millis();
            let check = Check {
                at: Timestamp::from_unix_seconds(now.div_euclid(1000)),
                millis: u64::try_from(now.saturating_sub(started)).unwrap_or(0),
                failure: result.err().map(|err| failure_text(&err)),
            };
            let _ = inbox.send(Completion::Health { service, check });
        })
    }
}

fn failure_text(err: &StorageError) -> String {
    let text = match err {
        // Its own text blames Supabase, and this may be about the site.
        StorageError::Network(msg) => format!("sem resposta ({msg})"),
        StorageError::Api {
            status, message, ..
        } if !message.starts_with("HTTP ") => format!("HTTP {status}: {message}"),
        other => other.to_string(),
    };
    text.chars().take(MAX_FAILURE_CHARS).collect()
}

fn can_check(session: &Session) -> Result<(), String> {
    if session.health.is_checking() {
        return Err("uma verificação já está em andamento".to_string());
    }
    // An expired token would make a healthy database look like it fails.
    if session.refreshing {
        return Err("o login está sendo renovado".to_string());
    }
    if Service::ALL
        .into_iter()
        .all(|service| session.unchecked_reason(service).is_some())
    {
        return Err("não há servidor para verificar".to_string());
    }
    Ok(())
}

/// Asks every service that can be checked for an answer.
fn check(session: &mut Session, params: &Value) -> Result<Value, EngineError> {
    no_params(params)?;
    session.health.started_at = Some(session.clock.now_unix_seconds());
    if let Some((transport, url)) = session.health.site.clone() {
        // A query never used before, so the browser's cache does not answer for the server.
        let url = format!("{url}?saude={}", session.clock.now_unix_millis());
        let on_done = session.time_check(Service::Site);
        ping(&*transport, url, Vec::new(), on_done);
    }
    if let Some(client) = session.supabase.clone() {
        client.check_auth(session.time_check(Service::Auth));
        if let Some(token) = session
            .supabase_session
            .as_ref()
            .map(|signed_in| signed_in.access_token.clone())
        {
            client.check_database(&token, session.time_check(Service::Database));
        }
    }
    Ok(Value::Null)
}
