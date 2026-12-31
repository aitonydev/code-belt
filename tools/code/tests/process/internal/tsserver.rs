use std::path::PathBuf;
use std::time::Duration;

use rustix::io::Errno;
use rustix::process::{Pid, test_kill_process};
use serde_json::json;
use tempfile::TempDir;

use super::TsServer;
use crate::session::launch::Launch;
use crate::session::{Budget, FailureKind, NoAnswer, Session, SessionEnd};

fn server(script: &str, bound: Duration) -> (TempDir, TsServer, Pid) {
    let folder = tempfile::tempdir().expect("a controlled server folder");
    std::fs::write(folder.path().join("server"), script).expect("the server script");
    let budget = Budget::after(bound);
    let launch = Launch::at(PathBuf::from("/bin/sh"), &["./server"]);
    let session = Session::from_launch(&launch, folder.path(), budget).expect("a started server");
    let raw = session.child_id().expect("the owned child");
    let pid = Pid::from_raw(i32::try_from(raw).expect("a Unix pid")).expect("a positive pid");
    assert_eq!(test_kill_process(pid), Ok(()));
    (folder, TsServer { session, budget }, pid)
}

#[test]
fn a_line_request_and_framed_answer_keep_the_same_child_until_explicit_end() {
    let (folder, mut server, pid) = server(
        r#"IFS= read -r request
printf '%s' "$request" > request
event='{"type":"event","event":"ready"}'
printf 'Content-Length: %s\r\n\r\n%s' "${#event}" "$event"
body='{"type":"response","request_seq":1,"command":"open","success":true,"body":{"ok":true}}'
printf 'Content-Length: %s\r\n\r\n%s' "${#body}" "$body"
exec sleep 30"#,
        Duration::from_secs(5),
    );
    assert_eq!(
        server.request(1, "open", &json!({"file":"a.ts"}), &|| false),
        Ok(Some(json!({"ok":true})))
    );
    let sent = std::fs::read(folder.path().join("request")).expect("the exact request");
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&sent).expect("request JSON"),
        json!({"seq":1,"type":"request","command":"open","arguments":{"file":"a.ts"}})
    );
    assert_eq!(test_kill_process(pid), Ok(()));
    assert_ended(server, pid);
}

#[test]
fn a_response_for_another_sequence_is_refused() {
    refuses_response(2, "open", true);
}

#[test]
fn a_response_for_another_command_is_refused() {
    refuses_response(1, "close", true);
}

#[test]
fn an_unsuccessful_response_is_refused() {
    refuses_response(1, "open", false);
}

fn refuses_response(sequence: u32, command: &str, success: bool) {
    let (folder, mut server, pid) = server(
        r#"IFS= read -r request
IFS= read -r body < response
printf 'Content-Length: %s\r\n\r\n%s' "${#body}" "$body"
exec sleep 30"#,
        Duration::from_secs(5),
    );
    let response = json!({
        "type":"response", "request_seq":sequence, "command":command,
        "success":success, "body":{"ok":true}
    });
    std::fs::write(folder.path().join("response"), format!("{response}\n")).expect("the server response");
    assert_eq!(
        server.request(1, "open", &json!({}), &|| false),
        Err(NoAnswer::Failed(
            FailureKind::Permanent,
            "TypeScript server did not answer open".to_owned()
        )),
        "{response}"
    );
    assert_ended(server, pid);
}

#[test]
fn a_cancelled_partial_line_write_still_has_an_observable_owned_end() {
    let (folder, mut server, pid) = server(
        r"dd bs=1 count=1 2>/dev/null > prefix
exec sleep 30",
        Duration::from_secs(5),
    );
    let marker = folder.path().join("prefix");
    let answer = server.request(1, "open", &json!({"text":"x".repeat(1 << 20)}), &|| {
        std::fs::metadata(&marker).is_ok_and(|value| value.len() == 1)
    });
    assert_eq!(answer, Err(NoAnswer::Stopped));
    assert_eq!(
        std::fs::read(marker).expect("a written request prefix"),
        b"{"
    );
    assert_ended(server, pid);
}

fn assert_ended(server: TsServer, pid: Pid) {
    assert!(matches!(
        server.end(Budget::after(Duration::from_secs(2))),
        SessionEnd::Settled
    ));
    assert_eq!(test_kill_process(pid), Err(Errno::SRCH));
}
