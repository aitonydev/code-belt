//! `code-belt session stop` while a question waits for a server that never finishes its start. The
//! stop ends that server, the question is told, and the workspace is free for the next one.

use std::process::Stdio;
use std::time::{Duration, Instant};

use ait_core::{OutcomeKind, exit_code};
use serde_json::{Value, json};

use super::silent_server::SilentQuestion;
use super::support::{still_running, two_files};

#[test]
fn a_stop_ends_a_server_that_loads_and_the_question_that_waits_for_it() {
    let root = two_files();
    let held = SilentQuestion::start(root.path());
    let mut waiting = held
        .asking(root.path())
        .stdout(Stdio::piped())
        .spawn()
        .expect("a second question about the same workspace");
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(held.provider_pids().len(), 1, "both wait for one server");
    assert!(waiting.try_wait().expect("the second question").is_none());

    let started = Instant::now();
    let stop = held.keeper.stop(root.path()).output().expect("run code");
    assert!(started.elapsed() < Duration::from_secs(5), "{stop:?}");
    let stopped: Value = serde_json::from_slice(&stop.stdout).expect("the stop outcome is JSON");
    assert_eq!(stopped["kind"], "answered", "{stopped}");
    assert_eq!(
        stopped["value"]["sessions"],
        json!([{ "workspace": root.path().to_string_lossy(), "settlement": { "kind": "reaped" } }]),
        "{stopped}"
    );
    assert_eq!(
        still_running(&held.servers, Duration::from_secs(2)),
        Vec::<u32>::new()
    );

    let output = waiting
        .wait_with_output()
        .expect("the second question ends");
    let refused = Some(i32::from(exit_code(OutcomeKind::Refused)));
    assert_eq!(output.status.code(), refused, "{output:?}");
    let refusal: Value = serde_json::from_slice(&output.stdout).expect("the refusal is JSON");
    assert_eq!(refusal["refusal"]["stage"], "start", "{refusal}");
    assert_eq!(held.provider_pids().len(), 1, "no other server started");
    held.end();
}
