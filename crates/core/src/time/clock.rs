//! The two sources of time: an injected monotonic [`Clock`], which reads no host clock, and the
//! one read of the wall clock for every executable. A tool takes the time of a call as a value
//! from its executable, so no crate below the executable reads a clock.
use std::time::Duration;

/// Monotonic time since a caller-selected origin. Production callers can supply a closure.
pub trait Clock {
    fn now(&self) -> Duration;
}

impl<F: Fn() -> Duration> Clock for F {
    fn now(&self) -> Duration {
        self()
    }
}
