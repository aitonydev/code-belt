//! Time for every tool: an instant in UTC to the second with its one RFC 3339 text
//! ([`Timestamp`]), the same instant to the nanosecond for a tool that reads sub-second times
//! ([`SubSecondTimestamp`]), an injected monotonic source ([`Clock`]), and the one read of the wall
//! clock for every executable ([`wall_clock`]).
//!
//! This crate holds no rule of any one tool. Its pure contract policy uses ait-core. Apart from
//! [`wall_clock`], which an executable calls once for the time of a call, nothing in it reads a
//! clock, a file or the environment, so a contract crate may depend on it.

mod clock;
mod sub_second;
mod timestamp;

pub use clock::Clock;
pub use sub_second::SubSecondTimestamp;
pub use timestamp::Timestamp;
