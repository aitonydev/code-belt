use super::fake::{Echo, ended, fake_server, started};
use crate::session::budget::Budget;
use crate::session::launch::Launch;
use crate::session::{NoAnswer, NotStarted, Session, SessionStartFailure};
use lsp_types::InitializedParams;
use lsp_types::notification::Initialized;
use lsp_types::request::Shutdown;
use std::time::Duration;

/// Guards: a budget spent before the spawn starts no server. The fake server would write its
/// marker when it runs, so the marker is the proof that no server ran.
#[test]
fn a_spent_budget_starts_no_server() {
    let folder = fake_server(|folder| format!("touch {}; exec sleep 30", folder.join("ran").display()));
    let launch = Launch::at(folder.path().join("tsrs"), &[]);
    let spent = Budget::until(Budget::now());
    let refused = Session::from_launch(&launch, folder.path(), spent);
    assert!(
        matches!(refused, Err(SessionStartFailure::BeforeStart(NotStarted::Failed(ref reason))) if reason.contains("budget")),
        "a spent budget refuses the start"
    );
    // A server that the refusal failed to prevent writes its marker at once; this bounds the wait.
    std::thread::sleep(Duration::from_secs(1));
    assert!(
        !folder.path().join("ran").exists(),
        "a server ran on a spent budget"
    );
}

/// Guards: a frame that the server does not take in time, which may leave it a partial frame,
/// closes the session, and the server is reaped before the caller is answered. The control
/// frame fits the pipe and leaves the session open.
#[test]
fn a_frame_the_server_does_not_take_in_time_closes_the_session_and_reaps_its_server() {
    let folder = fake_server(|_| "exec sleep 30".to_owned());
    let mut session = started(&folder, Duration::from_millis(300));
    let pid = session.child_id().expect("the server runs");
    session
        .notify::<Initialized>(InitializedParams {})
        .expect("a small frame fits the pipe");
    let refused = session
        .request::<Echo>("x".repeat(1 << 20), &|| false)
        .expect_err("a frame that the server never reads is not written");
    let NoAnswer::Failed(_, reason) = refused else {
        panic!("a bound is a failure, not a stop: {refused:?}");
    };
    assert!(
        reason.contains("did not finish within the bound") && reason.contains("the server was reaped"),
        "{reason}"
    );
    assert!(
        ended(pid),
        "the server {pid} still runs after its session closed"
    );
    let after = session
        .notify::<Initialized>(InitializedParams {})
        .expect_err("a closed session writes nothing");
    assert!(after.contains("the session is closed"), "{after}");
}

/// Guards: a timeout after a partial provider frame closes the session and awaits its child.
#[test]
fn a_timeout_after_a_partial_frame_closes_the_session_and_reaps_its_server() {
    let folder = fake_server(|_| r#"printf 'Content-Length: 500\r\n\r\n{"jsonrpc"'; sleep 30"#.to_owned());
    let mut session = started(&folder, Duration::from_millis(300));
    let pid = session.child_id().expect("the server runs");
    let refused = session
        .request::<Shutdown>((), &|| false)
        .expect_err("the frame never completes");
    let NoAnswer::Failed(_, reason) = refused else {
        panic!("a bound is a failure, not a stop: {refused:?}");
    };
    assert!(
        reason.contains("no answer within 300 ms") && reason.contains("the server was reaped"),
        "{reason}"
    );
    assert!(
        ended(pid),
        "the server {pid} still runs after its session closed"
    );
}

/// Control: an answer that arrives in time keeps the session open for the next frame.
#[test]
fn a_request_answered_in_time_keeps_its_session_open() {
    let folder =
        fake_server(|_| r#"printf 'Content-Length: 38\r\n\r\n{"jsonrpc":"2.0","id":1,"result":null}'; sleep 30"#.to_owned());
    let mut session = started(&folder, Duration::from_secs(5));
    session
        .request::<Shutdown>((), &|| false)
        .expect("the answer is read");
    session
        .notify::<Initialized>(InitializedParams {})
        .expect("the session is still open");
}
