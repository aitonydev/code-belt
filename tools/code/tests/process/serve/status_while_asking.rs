//! `code-belt session status` while a question holds its kept session. The question waits on the silent
//! server, which never answers, so it holds the session for its whole request bound. Status must
//! answer within its own bound and name that session as active, without waiting for the question.

use std::process::Stdio;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::silent_server::SilentQuestion;
use super::support::two_files;

/// How long a status may take while a question holds its session. A status that waits for the
/// question takes the question's whole request bound, which is longer.
const STATUS_BOUND: Duration = Duration::from_secs(5);

#[test]
fn a_status_during_a_question_answers_at_once_and_names_the_session_active() {
    let root = two_files();
    let held = SilentQuestion::start(root.path());

    let mut status = held.keeper.session("status");
    status.stdout(Stdio::piped());
    let mut child = status.spawn().expect("run code");
    let started = Instant::now();
    while child.try_wait().expect("the state of code").is_none() {
        if started.elapsed() >= STATUS_BOUND {
            let _ = child.kill();
            let _ = child.wait();
            panic!("session status did not answer within {STATUS_BOUND:?} while a question held its session");
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let output = child.wait_with_output().expect("the output of code");
    let status: Value = serde_json::from_slice(&output.stdout).expect("the outcome is JSON");

    assert_eq!(status["kind"], "answered", "{status}");
    assert_eq!(
        status["value"]["servers"],
        json!([{
            "workspace": root.path().to_string_lossy().into_owned(),
            "state": { "kind": "active" },
        }]),
        "{status}"
    );

    held.end();
}
