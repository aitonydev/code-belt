//! The limits of the keeper: how many sessions it holds, how many questions it answers at once, and
//! how long a session may stay unused. The environment sets each one. A caller that finds no keeper
//! reports the same values, so the defaults are read from this one place.

use std::env::VarError;
use std::str::FromStr;
use std::time::Duration;

/// The limits that the keeper of this machine runs with.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Limits {
    /// The most sessions that the keeper holds at once (`CODE_BELT_KEEPER_CAP`).
    pub(super) cap: u32,
    /// The most questions in flight at once (`CODE_BELT_KEEPER_INFLIGHT`).
    pub(super) inflight: u32,
    /// How long a session may go unused before it ends (`CODE_BELT_KEEPER_IDLE_SECONDS`).
    pub(super) idle: Duration,
}

impl Limits {
    /// The limits that the environment sets, and the default of each one that it does not.
    pub(super) fn of_this_machine() -> Result<Self, String> {
        Ok(Self {
            cap: setting("CODE_BELT_KEEPER_CAP", 16_u32)?.max(1),
            inflight: setting("CODE_BELT_KEEPER_INFLIGHT", 32_u32)?.max(1),
            idle: Duration::from_secs(setting("CODE_BELT_KEEPER_IDLE_SECONDS", 600_u64)?),
        })
    }
}

/// A number from the environment, or its default when the variable is absent.
fn setting<T: FromStr + Copy>(name: &str, default: T) -> Result<T, String> {
    parse_setting(name, std::env::var(name), default)
}

/// Takes the default only for an absent variable. A present value that is not a number is an
/// error that names the variable and the value, so a typo cannot run with a silent default.
fn parse_setting<T: FromStr + Copy>(name: &str, read: Result<String, VarError>, default: T) -> Result<T, String> {
    match read {
        Err(VarError::NotPresent) => Ok(default),
        Ok(value) => value
            .parse()
            .map_err(|_| format!("{name} must be a number, not {value:?}")),
        Err(error) => Err(format!("{name}: {error}")),
    }
}

#[cfg(test)]
#[path = "limits_tests.rs"]
mod tests;
