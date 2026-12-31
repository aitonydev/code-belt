//! The monotonic clock of a question. Only this module reads the host clock: a provider's
//! load bound and the phase timings take a clock as a value, so a test supplies its own.

use std::time::Instant;

/// Monotonic time, read when a deadline or a phase needs it.
pub(crate) trait Clock {
    fn now(&self) -> Instant;
}

/// The host's monotonic clock, used by every question of the executable.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Monotonic;

impl Clock for Monotonic {
    fn now(&self) -> Instant {
        Instant::now()
    }
}
