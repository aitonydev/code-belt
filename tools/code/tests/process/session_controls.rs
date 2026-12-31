//! Session controls reject keeper replies that do not belong to their declared operation.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixListener;
use std::process::Stdio;
use std::time::Duration;

use ait_core::{OutcomeKind, exit_code};
use serde_json::{Value, json};

#[test]
fn a_keeper_refusal_is_unavailable_instead_of_a_host_contract_fault() {
    for verb in ["status", "stop"] {
        let (folder, server) = refusing_keeper();
        let output = crate::asking::command()
            .args(["session", verb, "--json"])
            .env("CODE_BELT_KEEPER_DIR", folder.path())
            .output()
            .expect("run the real session control");
        let request = server
            .join()
            .expect("fixture thread")
            .expect("keeper exchange");
        let expected = if verb == "stop" {
            let workspace = std::fs::canonicalize(".").expect("the current workspace");
            json!({"stop":{"workspace":workspace}})
        } else {
            json!(verb)
        };
        assert_eq!(request, expected);
        assert!(
            !String::from_utf8_lossy(&output.stderr).contains("fault of code"),
            "{output:?}"
        );
        assert_eq!(
            output.status.code(),
            Some(i32::from(exit_code(OutcomeKind::Unavailable))),
            "{output:?}"
        );
        let answer: Value = serde_json::from_slice(&output.stdout).expect("typed unavailable answer");
        assert_eq!(answer["kind"], "unavailable", "{answer}");
        assert!(
            answer["missing"]["what"]
                .as_str()
                .is_some_and(|reason| reason.contains("missing field `workspace`")),
            "{answer}"
        );
        assert!(
            !folder.path().join("keeper.pid").exists(),
            "a control never starts a keeper"
        );
    }
}

#[test]
fn a_session_stop_request_refuses_a_missing_workspace_before_connecting() {
    let folder = tempfile::tempdir().expect("a private runtime folder");
    let mut child = crate::asking::command()
        .args(["session", "stop", "--request", "-", "--json", "--workspace"])
        .arg(folder.path().join("missing-workspace"))
        .env("CODE_BELT_KEEPER_DIR", folder.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("run the real session stop");
    child
        .stdin
        .take()
        .expect("request input")
        .write_all(b"{}")
        .expect("send the stop request");
    let output = child.wait_with_output().expect("read session stop");
    assert_eq!(output.status.code(), Some(3), "{output:?}");
    let answer: Value = serde_json::from_slice(&output.stdout).expect("typed refusal");
    assert_eq!(answer["kind"], "refused", "{answer}");
    assert_eq!(answer["refusal"]["kind"], "workspace_not_read", "{answer}");
    assert!(!folder.path().join("keeper.sock").exists());
}

#[test]
fn a_session_status_request_on_standard_input_asks_the_keeper() {
    let (folder, server) = refusing_keeper();
    let mut child = crate::asking::command()
        .args(["session", "status", "--request", "-", "--json"])
        .env("CODE_BELT_KEEPER_DIR", folder.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("run the real session status");
    child
        .stdin
        .take()
        .expect("request input")
        .write_all(b"{}")
        .expect("send the status request");
    let output = child.wait_with_output().expect("read session status");
    let asked = server
        .join()
        .expect("fixture thread")
        .expect("keeper exchange");
    assert_eq!(asked, json!("status"));
    let answer: Value = serde_json::from_slice(&output.stdout).expect("typed answer");
    assert_ne!(answer["reason"], "takes_no_request", "{answer}");
    assert_eq!(answer["kind"], "unavailable", "{answer}");
}

/// A private keeper folder whose socket refuses the first control it hears, and the thread that
/// returns what that control asked.
fn refusing_keeper() -> (
    tempfile::TempDir,
    std::thread::JoinHandle<std::io::Result<Value>>,
) {
    let folder = tempfile::Builder::new()
        .permissions(std::fs::Permissions::from_mode(0o700))
        .tempdir()
        .expect("a private keeper folder");
    let listener = UnixListener::bind(folder.path().join("keeper.sock")).expect("keeper socket");
    listener.set_nonblocking(true).expect("bound the fixture");
    (
        folder,
        std::thread::spawn(move || refuse_control(&listener)),
    )
}

fn refuse_control(listener: &UnixListener) -> std::io::Result<Value> {
    let started = std::time::Instant::now();
    let mut stream = loop {
        match listener.accept() {
            Ok((stream, _)) => break stream,
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                assert!(
                    started.elapsed() < Duration::from_secs(5),
                    "the control did not connect"
                );
                std::thread::sleep(Duration::from_millis(5));
            }
            Err(error) => return Err(error),
        }
    };
    stream.set_read_timeout(Some(Duration::from_secs(2)))?;
    let mut line = String::new();
    BufReader::new(&stream).read_line(&mut line)?;
    let request = serde_json::from_str(&line).expect("typed control request");
    let refused = json!({"refused":"the keeper could not read the question: missing field `workspace`"});
    writeln!(stream, "{refused}")?;
    Ok(request)
}
