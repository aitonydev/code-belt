use super::fixture::{POLL, REPLY_READ_STEP, WAIT};
use super::keeper::KeeperProcess;
use super::observe::socket_identity;
use super::pipes::marker_exists;
use serde_json::{Value, json};
use std::fs;
use std::path::Path;
use std::process::ExitStatus;
use std::time::Instant;

fn workspace_text(workspace: &Path) -> String {
    workspace.to_string_lossy().into_owned()
}

pub(super) fn workspace_status<'a>(status: &'a Value, workspace: &Path) -> &'a Value {
    let status = &status["answer"];
    assert_eq!(status["kind"], "answered", "{status}");
    assert_eq!(status["coverage"]["population"], 1, "{status}");
    let servers = status["value"]["servers"]
        .as_array()
        .expect("the keeper status lists its servers");
    assert_eq!(servers.len(), 1, "{status}");
    assert_eq!(
        servers[0]["workspace"],
        workspace_text(workspace),
        "{status}"
    );
    assert!(
        matches!(
            servers[0]["state"]["kind"].as_str(),
            Some("active" | "idle")
        ),
        "{status}"
    );
    &servers[0]["state"]
}

pub(super) fn assert_incomplete_workspace_stop(stop: &Value, workspace: &Path) {
    let (stop, workspace) = (&stop["answer"], workspace_text(workspace));
    assert_eq!(stop["kind"], "incomplete", "{stop}");
    assert_eq!(stop["coverage"]["population"], 1, "{stop}");

    let gaps = stop["coverage"]["gaps"]
        .as_array()
        .expect("the incomplete stop has gap records");
    assert_eq!(gaps.len(), 1, "{stop}");
    let gap = &gaps[0];
    assert_eq!(gap["kind"], "unsettled", "{stop}");
    assert_eq!(gap["workspace"], workspace, "{stop}");
    let gap_reason = gap["reason"]
        .as_str()
        .filter(|reason| !reason.is_empty())
        .expect("the unsettled gap has a reason");

    let sessions = stop["value"]["sessions"]
        .as_array()
        .expect("the incomplete stop retains its session answer");
    assert_eq!(sessions.len(), 1, "{stop}");
    assert_eq!(sessions[0]["workspace"], workspace, "{stop}");
    assert_eq!(sessions[0]["settlement"]["kind"], "unsettled", "{stop}");
    assert_eq!(sessions[0]["settlement"]["reason"], gap_reason, "{stop}");
}

fn assert_reaped_workspace_stop(stop: &Value, workspace: &Path) {
    let stop = &stop["answer"];
    assert_eq!(stop["kind"], "answered", "{stop}");
    assert_eq!(stop["coverage"]["population"], 1, "{stop}");
    assert_eq!(
        stop["value"]["sessions"],
        json!([{
            "workspace": workspace_text(workspace),
            "settlement": { "kind": "reaped" },
        }]),
        "{stop}"
    );
}

/// The first stop reply that is complete. A stop that is still waiting for a read is asked again.
pub(super) fn wait_for_pending_stop(keeper: &mut KeeperProcess, workspace: &Path) -> Value {
    let deadline = Instant::now() + WAIT;
    let request = json!({ "stop": { "workspace": workspace } });
    let mut last_observation = "no stop request attempted".to_owned();
    loop {
        assert!(
            keeper
                .child
                .try_wait()
                .expect("the keeper remains observable")
                .is_none(),
            "keeper exited before pending stop; last stop observation: {last_observation}"
        );
        let remaining = deadline.saturating_duration_since(Instant::now());
        assert!(
            !remaining.is_zero(),
            "no complete pending stop before deadline; last stop observation: {last_observation}"
        );
        match keeper.attempt(&request, REPLY_READ_STEP.min(remaining)) {
            Ok(stop) => return stop,
            Err(observation) => last_observation = observation,
        }
        std::thread::sleep(POLL.min(deadline.saturating_duration_since(Instant::now())));
    }
}

/// Asks for stops until the keeper exits. While it lives, its PID file and socket keep their identity,
/// and every stop reply is a settled answer or an unsettled one.
pub(super) fn stop_or_exit_after_release(
    keeper: &mut KeeperProcess,
    workspace: &Path,
    keeper_pid: u32,
    pid_file: &Path,
    socket: &Path,
    socket_stamp: (u64, u64),
    deadline: Instant,
) -> ExitStatus {
    let request = json!({ "stop": { "workspace": workspace } });
    let mut last_observation = "no post-release stop request attempted".to_owned();
    loop {
        if let Some(status) = keeper
            .child
            .try_wait()
            .expect("the keeper remains observable after release")
        {
            return status;
        }
        let endpoint = live_endpoint(keeper_pid, pid_file, socket, socket_stamp);
        let remaining = deadline.saturating_duration_since(Instant::now());
        assert!(
            !remaining.is_zero(),
            "keeper did not exit after pipe release; endpoint: {endpoint}; last stop observation: {last_observation}"
        );
        match keeper.attempt(&request, REPLY_READ_STEP.min(remaining)) {
            Ok(stop) => {
                assert_post_release_stop(&stop, workspace);
                last_observation = format!("stop reply: {stop}");
            }
            Err(observation) => last_observation = observation,
        }
        std::thread::sleep(POLL.min(deadline.saturating_duration_since(Instant::now())));
    }
}

/// While the keeper lives, its PID file and socket keep their identity. A marker may be absent, and
/// the result says which are present; a marker that is present must match.
fn live_endpoint(keeper_pid: u32, pid_file: &Path, socket: &Path, socket_stamp: (u64, u64)) -> String {
    let pid_present = marker_exists(pid_file);
    if pid_present {
        let pid_text = fs::read_to_string(pid_file).expect("read keeper PID marker while live");
        assert_eq!(
            pid_text,
            keeper_pid.to_string(),
            "same keeper PID while live"
        );
    }
    let socket_present = marker_exists(socket);
    if socket_present {
        assert_eq!(
            socket_identity(socket),
            socket_stamp,
            "same keeper socket while live"
        );
    }
    format!("pid_present={pid_present}, socket_present={socket_present}")
}

/// After release, a stop settles the workspace or finds it already reaped; pending owners remain explicit.
fn assert_post_release_stop(stop: &Value, workspace: &Path) {
    let answer = &stop["answer"];
    assert!(
        matches!(answer["kind"].as_str(), Some("answered" | "incomplete")),
        "unexpected post-release stop reply: {stop}"
    );
    if answer["kind"] == "answered" && answer["value"]["sessions"] == json!([]) {
        assert_eq!(answer["coverage"]["population"], 0, "{stop}");
    } else if answer["kind"] == "answered" {
        assert_reaped_workspace_stop(stop, workspace);
    } else {
        assert_incomplete_workspace_stop(stop, workspace);
    }
}

#[test]
fn a_post_release_stop_can_observe_an_already_reaped_workspace() {
    assert_post_release_stop(
        &json!({"answer": {"kind": "answered", "value": {"sessions": []}, "coverage": {"population": 0}}}),
        Path::new("/fixture/workspace"),
    );
}
