//! The rules of the answers of the keeper, each with the value that decides it.

use std::path::PathBuf;
use std::time::Duration;

use ait_core::{Missing, Outcome, OutcomeKind};
use code_contract::{ServerState, SessionGap};

use super::{status, status_unavailable, stop};
use crate::session::Settlement;
use crate::session::service::limits::Limits;

fn limits() -> Limits {
    Limits { cap: 4, inflight: 8, idle: Duration::from_secs(600) }
}

/// The value of an answer that is answered, or the kind of the outcome that is not.
fn answered<T, G, R>(outcome: Outcome<T, G, R>) -> T {
    match outcome {
        Outcome::Answered { value, .. } => value,
        other => panic!("the answer is {:?}, not answered", other.kind()),
    }
}

#[test]
fn a_stop_is_answered_only_when_every_session_was_reaped() {
    let reaped = stop(vec![
        (PathBuf::from("/a"), Settlement::Reaped),
        (PathBuf::from("/b"), Settlement::Reaped),
    ]);
    assert_eq!(reaped.kind(), OutcomeKind::Answered);
    let unsettled = stop(vec![
        (PathBuf::from("/a"), Settlement::Reaped),
        (
            PathBuf::from("/b"),
            Settlement::Unsettled("the child did not end".to_owned()),
        ),
    ]);
    assert_eq!(unsettled.kind(), OutcomeKind::Incomplete);
    let Outcome::Incomplete { coverage, .. } = unsettled else {
        panic!("an unsettled session makes the answer incomplete");
    };
    assert_eq!(coverage.population(), 2);
    assert_eq!(
        coverage.gaps(),
        [SessionGap::Unsettled { workspace: "/b".to_owned(), reason: "the child did not end".to_owned() }]
    );
}

#[test]
fn status_lists_each_server_with_its_state_and_the_configured_limits() {
    let answer = answered(status(
        vec![
            (PathBuf::from("/a"), ServerState::Active {}),
            (PathBuf::from("/b"), ServerState::Idle { running: true }),
            (PathBuf::from("/c"), ServerState::Idle { running: false }),
        ],
        limits(),
    ));
    let states: Vec<(&str, ServerState)> = answer
        .servers
        .iter()
        .map(|server| (server.workspace.as_str(), server.state.clone()))
        .collect();
    assert_eq!(
        states,
        [
            ("/a", ServerState::Active {}),
            ("/b", ServerState::Idle { running: true }),
            ("/c", ServerState::Idle { running: false }),
        ]
    );
    assert_eq!((answer.cap, answer.inflight_limit), (4, 8));
}

#[test]
fn no_keeper_answers_that_no_server_runs_and_that_no_session_ended() {
    let listed = answered(status(Vec::new(), limits()));
    assert_eq!(listed.servers, Vec::new());
    let ended = stop(Vec::new());
    assert_eq!(ended.kind(), OutcomeKind::Answered);
    let Outcome::Answered { coverage, .. } = ended else {
        panic!("no session is reaped by nothing");
    };
    assert_eq!(coverage.population, 0);
}

#[test]
fn an_unavailable_keeper_says_what_it_lacks() {
    let outcome =
        status_unavailable(Missing { what: "the keeper did not answer".to_owned(), get_it_with: "code-belt keep".to_owned() });
    assert_eq!(outcome.kind(), OutcomeKind::Unavailable);
}
