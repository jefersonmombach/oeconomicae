//! The current date, injected by the app so the engine never reads the system clock.

use std::fmt;

use oeconomicae_time::CivilDate;

/// Gives today's date in the user's time zone. The app supplies the real one; tests and demo
/// data use [`FixedClock`].
pub trait Clock: fmt::Debug + Send + Sync {
    fn today(&self) -> CivilDate;
}

/// A clock that always returns the same date.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FixedClock(pub CivilDate);

impl Clock for FixedClock {
    fn today(&self) -> CivilDate {
        self.0
    }
}
