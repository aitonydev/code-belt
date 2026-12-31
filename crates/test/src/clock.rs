//! A supplied monotonic time source for logic tested without reading the real clock.
use std::{cell::Cell, time::Duration};

use ait_core::time::Clock;

/// A clock advanced explicitly by a test; it never reads host time.
#[derive(Debug, Default)]
pub struct ManualClock(Cell<Duration>);

impl ManualClock {
    pub const fn new(now: Duration) -> Self {
        Self(Cell::new(now))
    }

    /// Advances monotonically; overflow leaves the clock unchanged.
    pub fn advance(&self, by: Duration) -> Option<Duration> {
        let next = self.0.get().checked_add(by)?;
        self.0.set(next);
        Some(next)
    }
}

impl Clock for ManualClock {
    fn now(&self) -> Duration {
        self.0.get()
    }
}
