//! The load of a shared rust-analyzer belongs to the keeper, not to the question that asked first. A
//! caller with a short limit would otherwise end the server, and its next try would load from the
//! start again, and never get an answer.

use std::cell::Cell;
use std::time::{Duration, Instant};

use ait_core::Outcome;

use super::super::Servers;
use super::worktrees::{ONE_CALL, calls_of_helper, crate_with, helper, of};
use crate::session::Budget;

#[test]
fn a_question_that_leaves_during_the_load_leaves_the_server_loading_for_the_next() {
    let servers = Servers::of_the_keeper(4);
    let home = crate_with(ONE_CALL);
    let code = of(&home, &servers);

    for _ in 0..3 {
        let left = code.refs(&helper(), || servers.starts() == 1);
        assert!(matches!(left, Outcome::Cancelled {}), "{left:?}");
        assert!(
            servers.serves(code.workspace()),
            "the server still loads after its caller left"
        );
    }
    assert_eq!(servers.starts(), 1, "one load serves every question");
    assert_eq!(calls_of_helper(&code), 1);
    assert_eq!(servers.starts(), 1);

    servers.stop(
        Some(code.workspace()),
        Budget::after(Duration::from_secs(10)),
    );
    assert!(!servers.serves(home.path()));
}

#[test]
fn a_worktree_that_ends_stops_its_load() {
    let servers = Servers::of_the_keeper(4);
    let home = crate_with(ONE_CALL);
    let code = of(&home, &servers);
    let checks = Cell::new(0);
    let left = code.refs(&helper(), || {
        checks.set(checks.get() + 1);
        servers.starts() == 1
    });
    assert!(matches!(left, Outcome::Cancelled {}), "{left:?}");

    let ending: Instant = Budget::now();
    servers.stop(
        Some(code.workspace()),
        Budget::after(Duration::from_secs(20)),
    );
    assert!(
        ending.elapsed() < Duration::from_secs(20),
        "the load was told to stop"
    );
    assert!(!servers.serves(home.path()));
}
