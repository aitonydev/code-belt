//! Exercises SIGTERM with the sole keeper slot held at a witnessed LSP frame boundary.

#[path = "drain_in_flight/assert.rs"]
mod assert;
#[path = "drain_in_flight/fixture.rs"]
mod fixture;
#[path = "drain_in_flight/keeper.rs"]
mod keeper;
#[path = "drain_in_flight/observe.rs"]
mod observe;
#[path = "drain_in_flight/pipes.rs"]
mod pipes;
#[path = "drain_in_flight/stop.rs"]
mod stop;

use self::assert::{assert_exited_cleanly, assert_pending_drain, hold_while_draining};
use self::fixture::WAIT;
use self::keeper::{KeeperProcess, active_grant_drains};
use self::observe::{answer, await_observation, pinned_process_is_running, socket_identity};
use self::pipes::{pinned_pipe_holder, pinned_witnessed_provider, provider_starts};
use self::stop::{stop_or_exit_after_release, workspace_status};
use super::support::{greet_request, two_files};
use serde_json::json;
use std::fs;
use std::time::{Duration, Instant};

#[test]
fn sigterm_cancels_an_acknowledged_request_during_keeper_drain() {
    let root = two_files();
    active_grant_drains(root.path(), "references", |declared| {
        assert_eq!(declared, 0);
    });
}

#[test]
fn sigterm_reaps_a_provider_with_an_incomplete_did_open_before_keeper_exit() {
    let root = two_files();
    let file = root.path().join("src/greet.ts");
    let text = fs::read_to_string(&file).expect("the pinned greet fixture");
    fs::write(&file, format!("{text}//{}\n", "x".repeat(1 << 20))).expect("pad didOpen");
    active_grant_drains(root.path(), "didOpen", |declared| {
        assert!(declared > 1 << 20);
    });
}

#[test]
fn sigterm_keeps_pending_provider_owner_until_cleanup_is_verified() {
    let root = two_files();
    let mut keeper = KeeperProcess::start(root.path(), "pending_cleanup", "3");
    let directory = keeper.folder.path().to_path_buf();
    let keeper_pid = await_observation(|| {
        fs::read_to_string(directory.join("keeper.pid"))
            .ok()?
            .trim()
            .parse::<u32>()
            .ok()
    });
    assert_eq!(keeper_pid, keeper.child.id());
    let socket_stamp = socket_identity(&directory.join("keeper.sock"));
    let scope = super::keeper_cgroup::ScopeSample::observe(keeper_pid, &directory);

    let caller = keeper.connect(&json!({
        "ask": { "workspace": root.path(), "question": { "refs": greet_request() } }
    }));
    let (pinned_provider, provider_pipe) = pinned_witnessed_provider(root.path(), &directory, keeper_pid);
    let holder = pinned_pipe_holder(root.path(), &directory, provider_pipe);
    assert!(pinned_process_is_running(&pinned_provider));
    let starts = directory.join("provider-starts");
    assert_eq!(provider_starts(&starts), 1);

    let started = Instant::now();
    keeper.send_sigterm();
    assert_eq!(answer(caller), json!({ "answer": { "kind": "cancelled" } }));
    let status = keeper.reply(&json!("status"), Duration::from_secs(2));
    workspace_status(&status, root.path());
    hold_while_draining(&mut keeper, root.path(), &holder, started);
    assert_pending_drain(&mut keeper, root.path(), &starts, keeper_pid, socket_stamp);

    holder
        .release_and_wait(Instant::now() + WAIT)
        .expect("release the exact inherited pipe holder");
    let status = stop_or_exit_after_release(
        &mut keeper,
        root.path(),
        keeper_pid,
        &directory.join("keeper.pid"),
        &directory.join("keeper.sock"),
        socket_stamp,
        Instant::now() + WAIT,
    );
    assert_exited_cleanly(&directory, status, &pinned_provider, &holder, &starts);
    super::keeper_cgroup::assert_scope_empty(&scope.group);
}
