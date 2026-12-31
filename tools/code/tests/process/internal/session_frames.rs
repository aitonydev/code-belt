use std::path::PathBuf;
use std::time::Duration;

use lsp_types::notification::DidOpenTextDocument;
use lsp_types::request::{Request, Shutdown};
use lsp_types::{DidOpenTextDocumentParams, TextDocumentItem};
use rustix::io::Errno;
use rustix::process::{Pid, test_kill_process};
use tempfile::TempDir;

use super::{Budget, Launch, Session};
use crate::session::{FailureKind, NoAnswer};

enum LargeRequest {}

impl Request for LargeRequest {
    type Params = String;
    type Result = ();
    const METHOD: &'static str = "code/test/large";
}

fn start_server(script: &str, budget: Budget) -> (TempDir, Session, Pid) {
    let folder = tempfile::tempdir().expect("a folder for the server");
    std::fs::write(folder.path().join("server"), script).expect("write the server");
    let launch = Launch::at(PathBuf::from("/bin/sh"), &["./server"]);
    let session = Session::from_launch(&launch, folder.path(), budget).expect("start the server");
    let raw = session.child_id().expect("the session owns the child");
    let pid = Pid::from_raw(i32::try_from(raw).expect("a Unix PID")).expect("a positive PID");
    assert_eq!(
        test_kill_process(pid),
        Ok(()),
        "the child exists before the request"
    );
    (folder, session, pid)
}

#[test]
fn cancelling_after_the_server_reads_a_frame_prefix_reaps_the_child_and_closes_the_session() {
    assert_partial_frame_is_settled(|session, text, stop| session.request::<LargeRequest>(text, stop));
}

#[test]
fn a_server_that_exits_during_startup_reports_its_redacted_diagnostic() {
    let secret = format!("ghp_{}", "a".repeat(36));
    let script = format!("IFS= read -r header\nprintf '%s\\n' 'fixture startup failed: {secret}' >&2\nexit 1");
    let (_folder, mut session, pid) = start_server(&script, Budget::after(Duration::from_secs(5)));
    let failure = session
        .request::<Shutdown>((), &|| false)
        .expect_err("the server exits");
    let NoAnswer::Failed(_, reason) = failure else {
        panic!("{failure:?}")
    };
    assert!(reason.contains("fixture startup failed"), "{reason}");
    assert!(reason.contains("[REDACTED:GITHUB_TOKEN]"), "{reason}");
    assert!(!reason.contains(&secret), "a credential must not escape");
    assert!(session.is_closed());
    assert_eq!(test_kill_process(pid), Err(Errno::SRCH));
}

#[test]
fn cancelling_did_open_mid_frame_reaps_the_child_and_closes_the_session() {
    assert_partial_frame_is_settled(|session, text, stop| {
        session.notify_stoppable::<DidOpenTextDocument>(
            DidOpenTextDocumentParams {
                text_document: TextDocumentItem {
                    uri: "file:///example.ts".parse().expect("a file URI"),
                    language_id: "typescript".to_owned(),
                    version: 1,
                    text,
                },
            },
            stop,
        )
    });
}

fn assert_partial_frame_is_settled(send: impl FnOnce(&mut Session, String, &dyn Fn() -> bool) -> Result<(), NoAnswer>) {
    let (folder, session, pid) = start_server(
        r#"IFS= read -r header && printf '%s\n' "$header" > prefix
exec sleep 30"#,
        Budget::after(Duration::from_secs(10)),
    );
    let mut session = session.with_bound(Duration::from_secs(3));
    let prefix = folder.path().join("prefix");
    let outcome = send(&mut session, "x".repeat(1 << 20), &|| {
        std::fs::metadata(&prefix).is_ok_and(|metadata| metadata.len() > 0)
    });

    let header = std::fs::read_to_string(prefix).expect("the child read the frame header");
    let size: usize = header
        .trim()
        .strip_prefix("Content-Length: ")
        .expect("a frame header")
        .parse()
        .expect("the declared body length");
    assert!(size > 1 << 20);
    assert_eq!(outcome, Err(NoAnswer::Stopped));
    assert_eq!(
        test_kill_process(pid),
        Err(Errno::SRCH),
        "the child was reaped"
    );
    let retry = session.request::<Shutdown>((), &|| false);
    assert!(matches!(retry, Err(NoAnswer::Failed(_, reason)) if reason.contains("the session is closed")));
}

#[test]
fn the_first_request_cannot_renew_the_deadline_given_to_spawn() {
    let deadline = Budget::now() + Duration::from_secs(1);
    let (folder, mut session, pid) = start_server(
        r#"if IFS= read -r header; then
    printf '%s\n' "$header" > received
    printf 'Content-Length: 38\r\n\r\n{"jsonrpc":"2.0","id":1,"result":null}'
fi
exec sleep 30"#,
        Budget::until(deadline),
    );
    std::thread::sleep(Budget::until(deadline).left());
    let outcome = session.request::<Shutdown>((), &|| false);
    assert!(matches!(outcome, Err(NoAnswer::Failed(_, reason)) if reason.contains("bound")));
    assert_eq!(
        test_kill_process(pid),
        Err(Errno::SRCH),
        "the child was reaped"
    );
    assert!(
        !folder.path().join("received").exists(),
        "no frame was sent"
    );
}

#[test]
fn a_stream_of_notifications_cannot_renew_the_request_deadline() {
    let (folder, mut session, pid) = start_server(
        r#"body='{"jsonrpc":"2.0","method":"window/logMessage","params":{}}'
printf started > started
while :; do printf 'Content-Length: %s\r\n\r\n%s' "${#body}" "$body"; done"#,
        Budget::after(Duration::from_secs(5)),
    );
    session = session.with_bound(Duration::from_millis(300));
    let outcome = session.request::<Shutdown>((), &|| false);
    assert!(matches!(
        outcome,
        Err(NoAnswer::Failed(FailureKind::Unsettled, reason))
            if reason.contains("no answer within 300 ms")
    ));
    assert_eq!(
        std::fs::read(folder.path().join("started")).expect("the server started its notification stream"),
        b"started"
    );
    assert_eq!(test_kill_process(pid), Err(Errno::SRCH));
}

#[test]
fn an_acknowledged_request_sends_lsp_cancellation_and_leaves_the_provider_reusable() {
    let (folder, mut session, pid) = start_server(
        r#"set -eu
cr=$(printf '\r')
read_frame() {
    IFS= read -r header
    size=${header#Content-Length: }
    size=${size%$cr}
    IFS= read -r separator
    test "$separator" = "$cr"
    dd bs=1 count="$size" 2>/dev/null
}
read_frame > request.new
mv request.new request
read_frame > cancel
read_frame > retry
printf 'Content-Length: 38\r\n\r\n{"jsonrpc":"2.0","id":2,"result":null}'
exec sleep 30"#,
        Budget::after(Duration::from_secs(10)),
    );
    let request = folder.path().join("request");
    assert_eq!(
        session.request::<Shutdown>((), &|| request.is_file()),
        Err(NoAnswer::Stopped)
    );
    session
        .request::<Shutdown>((), &|| false)
        .expect("the same child answers a subsequent request");
    let cancel = std::fs::read(folder.path().join("cancel")).expect("the cancellation frame");
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&cancel).expect("JSON cancellation"),
        serde_json::json!({"jsonrpc":"2.0","method":"$/cancelRequest","params":{"id":1}})
    );
    assert_eq!(test_kill_process(pid), Ok(()), "the provider is reusable");
}
