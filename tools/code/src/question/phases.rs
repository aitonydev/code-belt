//! The phase clock of one question, which a performance measurement reads.

use std::time::{Duration, Instant};

use crate::clock::{Clock, Monotonic};

/// How long each phase of one question took, for a performance measurement. A mark costs
/// one read of the clock it was given.
pub(crate) struct Phases {
    clock: Box<dyn Clock>,
    last: Instant,
    pub(crate) times: Vec<(&'static str, Duration)>,
}

impl Phases {
    pub(crate) fn start(clock: Box<dyn Clock>) -> Self {
        let last = clock.now();
        Self { clock, last, times: Vec::with_capacity(8) }
    }

    /// The phases of a question that runs on the host clock.
    pub(crate) fn host() -> Self {
        Self::start(Box::new(Monotonic))
    }

    /// Ends the phase that ran since the last mark.
    pub(crate) fn mark(&mut self, phase: &'static str) {
        let now = self.clock.now();
        self.times.push((phase, now - self.last));
        self.last = now;
    }
}
