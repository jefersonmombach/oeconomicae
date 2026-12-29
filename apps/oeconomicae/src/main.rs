#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unimplemented,
    clippy::todo,
    clippy::unreachable
)]

//! Oeconomicae: the desktop binary (used for development) and the web app, built from the same
//! crate. The clock and the id source are shared; `desktop` and `web` hold what each platform
//! does differently.

use oeconomicae_engine::{Clock, IdSource};
use oeconomicae_time::{CivilDate, Timestamp};

#[cfg(not(target_arch = "wasm32"))]
mod desktop;
#[cfg(target_arch = "wasm32")]
mod web;

#[cfg(not(target_arch = "wasm32"))]
fn main() -> std::process::ExitCode {
    desktop::run()
}

#[cfg(target_arch = "wasm32")]
fn main() {
    web::start();
}

/// The device's clock, with today's date in its local time zone (in the browser, the browser's
/// time zone). The only place the app reads the clock.
#[derive(Debug)]
struct LocalClock;

impl Clock for LocalClock {
    fn today(&self) -> CivilDate {
        CivilDate::from(chrono::Local::now().date_naive())
    }

    fn now_unix_seconds(&self) -> i64 {
        chrono::Utc::now().timestamp()
    }

    fn now_unix_millis(&self) -> i64 {
        chrono::Utc::now().timestamp_millis()
    }

    fn utc_offset_seconds(&self, at: Timestamp) -> i32 {
        use chrono::{Offset, TimeZone};
        chrono::Local
            .timestamp_opt(at.unix_seconds(), 0)
            .earliest()
            .map_or(0, |local| local.offset().fix().local_minus_utc())
    }
}

/// Random (version 4) UUIDs from the operating system's generator (in the browser,
/// `crypto.getRandomValues`). The only place the app
/// reads randomness.
#[derive(Debug)]
struct RandomIds;

impl IdSource for RandomIds {
    fn new_id(&self) -> Result<uuid::Uuid, String> {
        let mut bytes = [0_u8; 16];
        getrandom::fill(&mut bytes).map_err(|err| err.to_string())?;
        Ok(uuid::Builder::from_random_bytes(bytes).into_uuid())
    }
}
