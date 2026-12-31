//! The answers of the keeper to `session status` and `session stop`. Each one is built from what the
//! keeper holds, so the same function answers for a keeper that runs and for a machine with none.

use std::path::{Path, PathBuf};

use ait_core::{Missing, Outcome};
use code_contract::{
    ServerState, ServerStatus, SessionGap, SessionSettlement, SessionStatusAnswer, SessionStatusOutcome, SessionStopAnswer,
    SessionStopOutcome, StoppedSession,
};

use super::limits::Limits;
use crate::session::Settlement;

/// The answer of `session status`: each kept server, with its state, and the limits.
pub(super) fn status(servers: Vec<(PathBuf, ServerState)>, limits: Limits) -> SessionStatusOutcome {
    let population = count(servers.len());
    let servers = servers
        .into_iter()
        .map(|(workspace, state)| ServerStatus { workspace: text(&workspace), state })
        .collect();
    Outcome::settle(
        SessionStatusAnswer { servers, cap: limits.cap, inflight_limit: limits.inflight },
        population,
        Vec::new(),
    )
}

/// The answer of `session status` when the keeper did not answer.
pub(super) const fn status_unavailable(missing: Missing) -> SessionStatusOutcome {
    Outcome::Unavailable { missing }
}

/// The answer of `session stop`: how each kept session settled. It is answered when every one was
/// reaped; otherwise it is incomplete, with a gap for each one that was not.
pub(super) fn stop(ended: Vec<(PathBuf, Settlement)>) -> SessionStopOutcome {
    let population = count(ended.len());
    let gaps = ended
        .iter()
        .filter_map(|(workspace, settlement)| match settlement {
            Settlement::Reaped => None,
            Settlement::Unsettled(reason) => Some(SessionGap::Unsettled { workspace: text(workspace), reason: reason.clone() }),
        })
        .collect();
    let sessions = ended
        .into_iter()
        .map(|(workspace, settlement)| StoppedSession { workspace: text(&workspace), settlement: wire_settlement(settlement) })
        .collect();
    Outcome::settle(SessionStopAnswer { sessions }, population, gaps)
}

/// The answer of `session stop` when the keeper did not answer.
pub(super) const fn stop_unavailable(missing: Missing) -> SessionStopOutcome {
    Outcome::Unavailable { missing }
}

/// The settlement of one session, in the words of the contract. The exit code of a server is not
/// part of it.
fn wire_settlement(settlement: Settlement) -> SessionSettlement {
    match settlement {
        Settlement::Reaped => SessionSettlement::Reaped {},
        Settlement::Unsettled(reason) => SessionSettlement::Unsettled { reason },
    }
}

/// The length of a list of the answer. A keeper holds at most its cap of sessions, and no cap
/// reaches `u32::MAX`, so the conversion does not saturate in practice.
fn count(length: usize) -> u32 {
    u32::try_from(length).unwrap_or(u32::MAX)
}

fn text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

#[cfg(test)]
#[path = "control_tests.rs"]
mod tests;
