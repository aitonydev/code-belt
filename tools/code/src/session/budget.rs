//! The clock of a session: the only place in the session code that reads the monotonic clock. A
//! budget is fixed when it starts, and every step of an operation spends from the same deadline,
//! so that acquisition, spawn, the outgoing write and the response share one bound.

use std::time::{Duration, Instant};

/// The one allowance that stopping a child and reaping it may take together.
pub(crate) const SETTLEMENT: Duration = Duration::from_secs(2);

/// A monotonic deadline, fixed when the budget starts.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Budget {
    deadline: Instant,
}

impl Budget {
    /// The monotonic time now.
    pub(crate) fn now() -> Instant {
        Instant::now()
    }

    /// A budget that ends `bound` from now.
    pub(crate) fn after(bound: Duration) -> Self {
        Self { deadline: Self::now() + bound }
    }

    /// A budget that ends at `deadline`, for a deadline that a caller already fixed.
    pub(crate) const fn until(deadline: Instant) -> Self {
        Self { deadline }
    }

    pub(super) fn earlier(self, other: Self) -> Self {
        Self::until(self.deadline.min(other.deadline))
    }

    pub(crate) const fn deadline(self) -> Instant {
        self.deadline
    }

    /// The time left in the budget; zero once it is spent.
    pub(crate) fn left(self) -> Duration {
        self.deadline.saturating_duration_since(Self::now())
    }
}
