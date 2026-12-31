use super::fake::{assert_shutdown, ended, ends_within, fake_server, started, written_pid};
use crate::session::SessionEnd;
use crate::session::budget::{Budget, SETTLEMENT};
use std::time::Duration;

/// Guards: settling the server ends the work that it started, not only the server itself. The
/// grandchild stays in the group of the server, so a kill of the server alone would leave it.
#[test]
fn settling_a_server_ends_the_work_that_it_started() {
    let folder = fake_server(|folder| {
        format!(
            "sleep 60 & echo $! > '{}'\nsleep 30",
            folder.join("grandchild.pid").display()
        )
    });
    let session = started(&folder, Duration::from_secs(5));
    let leader = session.child_id().expect("the server runs");
    let grandchild = written_pid(&folder.path().join("grandchild.pid"));
    assert!(
        matches!(session.end(Budget::after(SETTLEMENT)), SessionEnd::Settled),
        "the server was killed and its cleanup was verified"
    );
    assert!(ended(leader), "the server {leader} still runs");
    assert!(
        ends_within(grandchild, Duration::from_secs(2)),
        "the grandchild {grandchild} outlived its server"
    );
}

/// Guards: dropping a session settles its server, so no server outlives the value that owns it.
#[test]
fn dropping_a_session_ends_its_server() {
    let folder = fake_server(|_| "exec sleep 30".to_owned());
    let session = started(&folder, Duration::from_secs(5));
    let pid = session.child_id().expect("the server runs");
    assert!(!ended(pid), "the observer must identify the live server");
    drop(session);
    assert!(
        ended(pid),
        "the server {pid} still runs after its session was dropped"
    );
}

#[test]
fn provider_shutdown_sends_exit_then_observes_or_forces_the_end() {
    for (after_exit, ends_itself) in [
        ("open(\"ended\",\"w\").close()", true),
        (
            "import time; time.sleep(30); open(\"ended\",\"w\").close()",
            false,
        ),
    ] {
        let folder = fake_server(|_| {
            r#"exec /usr/bin/python3 -c 'import json,os,sys
stream=sys.stdin.buffer
open("ready","w").write(str(os.getpid()))
def receive():
    size=0
    while True:
        line=stream.readline()
        if line==b"\r\n": break
        if not line: raise SystemExit(9)
        if line.lower().startswith(b"content-length:"): size=int(line.split(b":",1)[1])
    return json.loads(stream.read(size))
request=receive()
assert request["method"]=="shutdown",request
body=json.dumps({"jsonrpc":"2.0","id":request["id"],"result":None}).encode()
sys.stdout.buffer.write(b"Content-Length: "+str(len(body)).encode()+b"\r\n\r\n"+body)
sys.stdout.buffer.flush()
notification=receive()
assert notification["method"]=="exit",notification
open("graceful","w").write("shutdown,exit")
AFTER_EXIT'
"#
            .replace("AFTER_EXIT", after_exit)
        });
        let session = started(&folder, Duration::from_secs(5));
        // The budget is for the shutdown, so the time that Python takes to start is not part of it.
        let server = written_pid(&folder.path().join("ready"));
        assert_eq!(session.child_id(), Some(server));
        assert_shutdown(session, Duration::from_millis(600));
        assert_eq!(
            std::fs::read_to_string(folder.path().join("graceful")).unwrap(),
            "shutdown,exit"
        );
        assert_eq!(folder.path().join("ended").exists(), ends_itself);
    }
}

#[test]
fn a_provider_ignoring_shutdown_is_stopped_within_the_same_end_budget() {
    let folder = fake_server(|_| "exec sleep 30".to_owned());
    let session = started(&folder, Duration::from_secs(5));
    assert_shutdown(session, Duration::from_millis(200));
}
