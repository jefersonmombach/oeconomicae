//! The current date and time, injected by the app so the engine never reads the system clock.

use std::fmt;

use oeconomicae_time::{CivilDate, Timestamp};

/// Gives today's date in the user's time zone and the current instant. The app supplies the
/// real one; tests and demo data use [`FixedClock`].
pub trait Clock: fmt::Debug + Send + Sync {
    fn today(&self) -> CivilDate;
    /// Seconds since 1970-01-01 UTC; schedules token refreshes.
    fn now_unix_seconds(&self) -> i64;
    /// Milliseconds since 1970-01-01 UTC; times how long a server takes to answer.
    fn now_unix_millis(&self) -> i64 {
        self.now_unix_seconds().saturating_mul(1000)
    }
    /// How far east of UTC the user's wall clock was at `at`, in seconds; shows the database's
    /// timestamps in local time.
    fn utc_offset_seconds(&self, at: Timestamp) -> i32;
}

/// A clock stopped at midnight UTC of one date, in UTC.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FixedClock(pub CivilDate);

impl Clock for FixedClock {
    fn today(&self) -> CivilDate {
        self.0
    }

    fn now_unix_seconds(&self) -> i64 {
        CivilDate::new(1970, 1, 1)
            .map_or(0, |epoch| epoch.days_until(self.0).saturating_mul(86_400))
    }

    fn utc_offset_seconds(&self, _at: Timestamp) -> i32 {
        0
    }
}
