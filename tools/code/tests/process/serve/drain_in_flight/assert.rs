use super::super::support::greet_request;
use super::fixture::CLOSE_BOUND;
use super::keeper::KeeperProcess;
use super::observe::{pinned_process_is_running, socket_identity};
use super::pipes::{ReleasePipeHolder, provider_starts};
use super::stop::{assert_incomplete_workspace_stop, wait_for_pending_stop, workspace_status};
use serde_json::json;
use std::fs::{self, File};
use std::path::Path;
use std::process::ExitStatus;
use std::time::{Duration, Instant};

/// Until the initial bounds have passed, the keeper keeps its PID, its socket and its answers, and
/// the detached pipe holder keeps the provider's pipe. The bounds are the two-second wait for
/// questions in flight and the five-second initial settlement, plus one second of slack.
pub(super) fn hold_while_draining(keeper: &mut KeeperProcess, root: &Path, holder: &ReleasePipeHolder, started: Instant) {
    let directory = keeper.folder.path().to_path_buf();
    let pid_file = directory.join("keeper.pid");
    let socket = directory.join("keeper.sock");
    let keeper_pid = keeper.child.id();
    let socket_stamp = socket_identity(&socket);
    let initial_bound = Duration::from_secs(8);
    while started.elapsed() < initial_bound {
        assert!(
            keeper
                .child
                .try_wait()
                .expect("the keeper exit state")
                .is_none(),
            "the keeper exited before the initial drain and settlement bounds"
        );
        assert_eq!(
            fs::read_to_string(&pid_file).expect("the retained keeper PID"),
            keeper_pid.to_string()
        );
        assert_eq!(socket_identity(&socket), socket_stamp);
        assert!(
            holder.same_running_process(),
            "the same detached child still holds the provider pipe"
        );
        let status = keeper.reply(&json!("status"), Duration::from_secs(1));
        workspace_status(&status, root);
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// A new question while the keeper drains is told to come again, and starts no provider.
fn assert_draining_refusal(keeper: &KeeperProcess, root: &Path, starts: &Path) {
    let turned_away = keeper.reply(
        &json!({ "ask": { "workspace": root, "question": { "refs": greet_request() } } }),
        Duration::from_secs(1),
    );
    assert!(
        turned_away["later"]
            .as_str()
            .is_some_and(|detail| detail.contains("drain")),
        "{turned_away}"
    );
    assert_eq!(
        provider_starts(starts),
        1,
        "the question started no provider"
    );
}

/// While the provider's cleanup is pending, the keeper answers a stop that is incomplete and a
/// status that is active, turns a new question away, and keeps its PID and socket.
pub(super) fn assert_pending_drain(
    keeper: &mut KeeperProcess,
    root: &Path,
    starts: &Path,
    keeper_pid: u32,
    socket_stamp: (u64, u64),
) {
    let pid_file = keeper.folder.path().join("keeper.pid");
    let socket = keeper.folder.path().join("keeper.sock");
    let pending = wait_for_pending_stop(keeper, root);
    assert_incomplete_workspace_stop(&pending, root);
    let pending_status = keeper.reply(&json!("status"), CLOSE_BOUND);
    assert_eq!(
        workspace_status(&pending_status, root)["kind"],
        "active",
        "{pending_status}"
    );
    assert_draining_refusal(keeper, root, starts);
    assert_eq!(socket_identity(&socket), socket_stamp);
    assert_eq!(
        fs::read_to_string(&pid_file).expect("the same keeper PID"),
        keeper_pid.to_string()
    );
}

/// After the release, the keeper exits with status 0, its markers are gone, and the provider and
/// the pipe holder that it owned have ended.
pub(super) fn assert_exited_cleanly(
    directory: &Path,
    status: ExitStatus,
    pinned_provider: &File,
    holder: &ReleasePipeHolder,
    starts: &Path,
) {
    assert_eq!(status.code(), Some(0), "the same keeper exits cleanly");
    assert!(
        !directory.join("keeper.sock").exists(),
        "the socket is removed after verified cleanup"
    );
    assert!(
        !directory.join("keeper.pid").exists(),
        "the PID is removed after verified cleanup"
    );
    assert!(
        !pinned_process_is_running(pinned_provider),
        "the original provider is gone"
    );
    assert!(
        !pinned_process_is_running(&holder.process),
        "the original pipe holder is gone"
    );
    assert_eq!(
        provider_starts(starts),
        1,
        "cleanup did not start a replacement provider"
    );
}
