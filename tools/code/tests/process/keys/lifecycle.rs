//! Process lifetime: the server ends with its question, its input closes, or the question is interrupted.

use rustix::process::{Pid, Signal, kill_process};

use super::*;

/// The language server that Code Belt started: the first child that is not a version probe. Code Belt asks
/// each program for its version with `--version` before it starts the server, so that probe is a
/// child too, and it exits within milliseconds. A child with no command line has exited already.
///
/// The bound covers the first snapshot, which Code Belt takes before it starts the server. Measured on
/// the typescript fixture in this build profile, that snapshot takes 1.2 to 3 seconds of CPU when the
/// machine is idle, and the wall time grows with the load: 11 seconds with twice as many busy
/// processes as CPUs.
pub(super) fn wait_for_server_child(process_id: u32) -> u32 {
    let path = format!("/proc/{process_id}/task/{process_id}/children");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    loop {
        if let Ok(children) = std::fs::read_to_string(&path)
            && let Some(child) = children
                .split_whitespace()
                .map(|child| child.parse::<u32>().expect("the process id of a child"))
                .find(|&child| is_language_server(child))
        {
            return child;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "Code Belt did not start its language server"
        );
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

fn is_language_server(process_id: u32) -> bool {
    std::fs::read(format!("/proc/{process_id}/cmdline"))
        .is_ok_and(|command| !command.is_empty() && !command.ends_with(b"--version\0"))
}

pub(super) fn send_signal(process_id: u32, signal: Signal) {
    let process = i32::try_from(process_id)
        .ok()
        .and_then(Pid::from_raw)
        .expect("the captured process id");
    // A separate `kill` can start later than a short question ends.
    let sent = kill_process(process, signal);
    assert!(
        sent.is_ok() || (signal == Signal::KILL && !process_running(process_id)),
        "the signal {signal:?} was not sent: {sent:?}"
    );
}

/// A process that ended between observation and signalling already meets a kill's goal.
#[test]
fn killing_a_process_that_has_already_ended_succeeds() {
    let mut server = Command::new("true").spawn().expect("start the server");
    let id = server.id();
    assert!(server.wait().expect("reap the server").success());
    assert!(!process_running(id));
    send_signal(id, Signal::KILL);
    assert!(!process_running(id));
}

/// An interrupt must reach a running question; an already-ended question proves no interrupt.
#[test]
#[should_panic(expected = "was not sent")]
fn interrupting_a_process_that_has_already_ended_still_fails() {
    let mut question = Command::new("true").spawn().expect("start the question");
    let id = question.id();
    assert!(question.wait().expect("reap the question").success());
    send_signal(id, Signal::INT);
}

/// Whether the process is there and is no zombie.
fn process_running(process_id: u32) -> bool {
    let Ok(stat) = std::fs::read_to_string(format!("/proc/{process_id}/stat")) else {
        return false;
    };
    stat.split_whitespace()
        .nth(2)
        .is_none_or(|state| state != "Z")
}

/// The wait for a server that Code Belt ends itself.
const ENDED_BY_CODE: std::time::Duration = std::time::Duration::from_secs(3);

// Allow loaded servers time to exit after stdin closes; return as soon as the process ends.
const ENDED_BY_ITS_CLOSED_INPUT: std::time::Duration = std::time::Duration::from_secs(30);

/// Whether the process is gone within the limit. It returns as soon as the process is gone.
fn ends_within(process_id: u32, limit: std::time::Duration) -> bool {
    let deadline = std::time::Instant::now() + limit;
    while process_running(process_id) && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    !process_running(process_id)
}

fn assert_ends(process_id: u32, after: &str, limit: std::time::Duration) {
    let ended = ends_within(process_id, limit);
    if !ended {
        // The test leaves no process behind when it fails.
        send_signal(process_id, Signal::KILL);
    }
    assert!(
        ended,
        "the server {process_id} is still there {limit:?} after {after}"
    );
}

#[test]
fn the_server_ends_when_the_question_is_interrupted_and_when_code_is_killed() {
    let root = make_fixture("typescript");
    with_many_uses(root.path());

    let interrupted = start_a_long_question(root.path());
    let server = wait_for_server_child(interrupted.id());
    send_signal(interrupted.id(), Signal::INT);
    let output = interrupted
        .wait_with_output()
        .expect("wait after the interrupt");
    assert_eq!(output.status.code(), Some(130));
    let answer: Value = serde_json::from_slice(&output.stdout).expect("one line of JSON");
    assert_eq!(answer, json!({ "kind": "cancelled" }));
    assert_ends(server, "the interrupt of Code Belt", ENDED_BY_CODE);

    // A killed Code Belt runs no code. The server ends because its input is closed.
    let mut killed = start_a_long_question(root.path());
    let server = wait_for_server_child(killed.id());
    killed.kill().expect("kill the captured Code Belt process");
    let status = killed.wait().expect("wait after the kill");
    assert_eq!(status.signal(), Some(9));
    assert_ends(server, "the kill of Code Belt", ENDED_BY_ITS_CLOSED_INPUT);
}

/// The real server ends when its input closes, so the test above passes with a Code Belt that never
/// ends its server. This stand-in reads nothing and ends by itself only after a minute: it is
/// gone at once only when Code Belt ends it.
#[test]
fn a_server_that_does_not_watch_its_input_is_ended_with_the_question() {
    use std::os::unix::fs::PermissionsExt as _;

    let root = workspace(&[("src/kept.ts", "export const kept = 1;\n")], true);
    let programs = TempDir::new().expect("a folder for the stand-in server");
    let stand_in = programs.path().join("tsrs");
    std::fs::write(&stand_in, "#!/bin/sh\nexec sleep 60\n").expect("the stand-in server");
    std::fs::set_permissions(&stand_in, std::fs::Permissions::from_mode(0o755)).expect("make the stand-in a program");
    let mut path = std::ffi::OsString::from(programs.path());
    path.push(":");
    path.push(std::env::var_os("PATH").expect("a search path"));
    let question = crate::asking::command()
        .args(["refs", "src/kept.ts#kept", "--json", "--workspace"])
        .arg(root.path())
        .env("PATH", path)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .expect("start code");
    let server = wait_for_server_child(question.id());
    send_signal(question.id(), Signal::INT);
    let output = question
        .wait_with_output()
        .expect("wait after the interrupt");
    assert_eq!(output.status.code(), Some(130), "{}", stdout(&output));
    assert_ends(server, "the question ended", ENDED_BY_CODE);
}
