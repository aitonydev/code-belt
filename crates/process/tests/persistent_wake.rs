//! A reply from an owned child ends the wait at once; the poll interval only bounds how late a
//! cancellation is noticed.

use ait_process::{ChildBounds, ChildCommand, OwnedChild};
use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};

/// Long enough that a wait on a loaded machine is not taken for a wait that slept it whole.
const POLL: Duration = Duration::from_secs(5);

#[test]
fn a_reply_wakes_the_reader_before_the_poll_interval_ends() {
    let deadline = Instant::now() + Duration::from_secs(30);
    let bounds = ChildBounds {
        stdout_pending_bytes: 64,
        stderr_tail_bytes: 64,
        grace: Duration::from_millis(20),
        settlement: Duration::from_secs(1),
        poll_interval: POLL,
    };
    let command = ChildCommand { program: "/bin/cat".into(), args: Vec::new(), cwd: "/".into(), environment: BTreeMap::new() };
    let mut child = OwnedChild::spawn(command, bounds, deadline, &|| false).unwrap_or_else(|_| panic!("cat did not start"));
    let started = Instant::now();
    child
        .write_until(b"a", deadline, &|| false)
        .unwrap_or_else(|ending| panic!("write failed: {ending:?}"));
    let mut byte = [0];
    let count = child
        .read_until(&mut byte, deadline, &|| false)
        .unwrap_or_else(|ending| panic!("read failed: {ending:?}"));
    let waited = started.elapsed();
    let _ = child.stop();
    assert_eq!((count, byte), (1, *b"a"));
    assert!(
        waited < POLL / 2,
        "the reply took {waited:?}: the wait slept a whole poll interval ({POLL:?})"
    );
}
