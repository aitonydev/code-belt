use crate::session::budget::Budget;
use crate::session::launch::Launch;
use crate::session::{Session, SessionEnd};
use lsp_types::request::Request;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::time::Duration;
use tempfile::TempDir;

/// A request whose parameter can be as large as a test needs.
pub(super) enum Echo {}

impl Request for Echo {
    type Params = String;
    type Result = ();
    const METHOD: &'static str = "code/test/echo";
}

/// A folder holding a fake server: a shell script that runs what `body` says, given the folder.
pub(super) fn fake_server(body: impl FnOnce(&Path) -> String) -> TempDir {
    let folder = tempfile::tempdir().expect("a folder for the fake server");
    let script = folder.path().join("tsrs");
    let text = format!("#!/bin/sh\n{}\n", body(folder.path()));
    std::fs::write(&script, text).expect("write the fake server");
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).expect("make the fake server run");
    folder
}

/// The session of the fake server in `folder`, started with a request bound of `bound`.
pub(super) fn started(folder: &TempDir, bound: Duration) -> Session {
    let launch = Launch::at(folder.path().join("tsrs"), &[]);
    Session::from_launch(
        &launch,
        folder.path(),
        Budget::after(Duration::from_secs(60)),
    )
    .expect("the fake server starts")
    .with_bound(bound)
}

/// Whether process `pid` has ended: it is gone, or it is a zombie that nobody has reaped.
pub(super) fn ended(pid: u32) -> bool {
    let Some(process) = i32::try_from(pid)
        .ok()
        .and_then(rustix::process::Pid::from_raw)
    else {
        return false;
    };
    rustix::process::test_kill_process(process) == Err(rustix::io::Errno::SRCH) || is_zombie(pid)
}

/// Only Linux tells it here. Elsewhere a zombie counts as a process that still runs.
fn is_zombie(pid: u32) -> bool {
    cfg!(target_os = "linux")
        && std::fs::read_to_string(format!("/proc/{pid}/stat")).is_ok_and(|stat| {
            stat.rsplit_once(')')
                .is_some_and(|(_, rest)| rest.trim_start().starts_with('Z'))
        })
}

/// Waits for process `pid` to end, within `bound`.
pub(super) fn ends_within(pid: u32, bound: Duration) -> bool {
    let budget = Budget::after(bound);
    while !ended(pid) {
        if budget.left().is_zero() {
            return false;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    true
}

/// The process id that the fake server wrote to `file`, once it has written it.
pub(super) fn written_pid(file: &Path) -> u32 {
    let budget = Budget::after(Duration::from_secs(5));
    loop {
        if let Some(pid) = std::fs::read_to_string(file)
            .ok()
            .and_then(|text| text.trim().parse().ok())
        {
            return pid;
        }
        assert!(
            !budget.left().is_zero(),
            "the fake server wrote no process id"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

pub(super) fn assert_shutdown(session: Session, bound: Duration) {
    let pid = session.child_id().expect("the server runs");
    let began = Budget::now();
    let ending = session.shutdown(Budget::after(bound));
    assert!(matches!(ending, SessionEnd::Settled), "{ending:?}");
    assert!(ended(pid), "the server {pid} still runs");
    assert!(
        began.elapsed() < bound + Duration::from_millis(800),
        "shutdown exceeded its caller budget"
    );
}
