//! The one read of the wall clock for every executable. A tool takes the time of a call as a value
//! from its executable, so no crate below the executable reads a clock.
use std::time::{SystemTime, UNIX_EPOCH};

use ait_core::time::Timestamp;

/// The time now, read once from the wall clock: the instant to the second, and the nanoseconds
/// past it. `None` when the clock is set before 1970 or after 9999.
#[must_use]
pub fn wall_clock() -> Option<(Timestamp, u32)> {
    let since = SystemTime::now().duration_since(UNIX_EPOCH).ok()?;
    let second = Timestamp::from_unix_seconds(i64::try_from(since.as_secs()).ok()?)?;
    Some((second, since.subsec_nanos()))
}

/// A monotonic clock whose origin is this call, for caller-owned bounded waits.
pub fn monotonic() -> impl ait_core::time::Clock {
    let origin = std::time::Instant::now();
    move || origin.elapsed()
}
