//! Ids for new rows, injected like the clock: the app supplies random UUIDs, tests a sequence.
//! The model checks every row before it is written, so its id must exist before the database
//! sees it.

use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};

use uuid::Uuid;

/// Gives a new, unique row id, or why none is available.
pub trait IdSource: fmt::Debug + Send + Sync {
    fn new_id(&self) -> Result<Uuid, String>;
}

/// Ids 1, 2, 3… above 2^64, for tests and the demo (clear of the small ids fixtures use).
#[derive(Debug, Default)]
pub struct SequentialIds(AtomicU64);

impl IdSource for SequentialIds {
    fn new_id(&self) -> Result<Uuid, String> {
        let n = self.0.fetch_add(1, Ordering::Relaxed).wrapping_add(1);
        Ok(Uuid::from_u128((1_u128 << 64) | u128::from(n)))
    }
}
