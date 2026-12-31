//! The questions in flight of the service, their limit, and when the last one ended. Only the accept
//! loop takes a slot, so the check of the count and its increment never interleave with another take.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use crate::session::Budget;

struct Use {
    count: usize,
    last: Instant,
}

/// The questions in flight and their limit.
pub(super) struct Slots {
    used: Arc<Mutex<Use>>,
    cap: usize,
}

/// One question in flight. The question gives it back when it ends.
pub(super) struct Slot(Arc<Mutex<Use>>);

impl Slots {
    pub(super) fn new(cap: usize) -> Self {
        Self { used: Arc::new(Mutex::new(Use { count: 0, last: Budget::now() })), cap }
    }

    pub(super) fn take(&self) -> Option<Slot> {
        let mut used = self.used.lock().unwrap_or_else(PoisonError::into_inner);
        if used.count >= self.cap {
            return None;
        }
        used.count += 1;
        drop(used);
        Some(Slot(Arc::clone(&self.used)))
    }

    /// Whether no question is in flight, and none was for `quiet`.
    pub(super) fn idle_for(&self, quiet: Duration) -> bool {
        let used = self.used.lock().unwrap_or_else(PoisonError::into_inner);
        used.count == 0 && used.last.elapsed() >= quiet
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        let mut used = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        used.count -= 1;
        used.last = Budget::now();
    }
}
