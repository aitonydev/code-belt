//! The text of `session status` and `session stop`: the first line says how the call ended, then one
//! line for each kept session. The JSON form holds the same values.

use ait_core::Outcome;
use code_contract::{ServerState, SessionSettlement, SessionStatusOutcome, SessionStopOutcome};

use super::lines::line;

/// The text of one `session status`: each kept server with its state, and the limits.
pub(crate) fn session_status(outcome: &SessionStatusOutcome) -> String {
    let mut text = String::new();
    match outcome {
        Outcome::Answered { value, .. } => {
            line(
                &mut text,
                &format!("answered: {} kept servers", value.servers.len()),
            );
            for server in &value.servers {
                line(
                    &mut text,
                    &format!("  {}: {}", server.workspace, state_words(&server.state)),
                );
            }
            line(
                &mut text,
                &format!(
                    "limits: at most {} kept servers, {} questions in flight",
                    value.cap, value.inflight_limit
                ),
            );
        }
        Outcome::Unavailable { missing } => line(&mut text, &missing.to_string()),
        _ => line(
            &mut text,
            "unavailable: this ending is not one of session status",
        ),
    }
    text
}

/// The words that say the state of one kept server.
const fn state_words(state: &ServerState) -> &'static str {
    match state {
        ServerState::Active {} => "active",
        ServerState::Idle { running: true } => "idle, running",
        ServerState::Idle { running: false } => "idle, not running",
    }
}

/// The text of one `session stop`: how many kept sessions settled, then each one with its settlement.
pub(crate) fn session_stop(outcome: &SessionStopOutcome) -> String {
    let value = match outcome {
        Outcome::Answered { value, .. } | Outcome::Incomplete { value, .. } => value,
        Outcome::Refused { refusal } => return format!("refused: {refusal}\n"),
        Outcome::Unavailable { missing } => return format!("{missing}\n"),
        Outcome::Cancelled {} => return "cancelled\n".to_owned(),
    };
    let unsettled = value
        .sessions
        .iter()
        .filter(|session| matches!(session.settlement, SessionSettlement::Unsettled { .. }))
        .count();
    let total = value.sessions.len();
    let mut text = if unsettled == 0 {
        format!("answered: {total} kept servers ended\n")
    } else {
        format!("incomplete: {unsettled} of {total} kept servers did not settle\n")
    };
    value.sessions.iter().for_each(|session| {
        let words = match &session.settlement {
            SessionSettlement::Reaped {} => format!("  {}: reaped", session.workspace),
            SessionSettlement::Unsettled { reason } => {
                format!("  {}: not settled: {reason}", session.workspace)
            }
        };
        line(&mut text, &words);
    });
    text
}
