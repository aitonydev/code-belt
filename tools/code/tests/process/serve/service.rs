//! The service of kept servers, tested with the built executable and the pinned language server: its
//! limit on questions in flight, its recovery from a stale socket, its drain on the termination
//! signal with every server settled, and a lifetime of a question that never starts it.

use std::os::unix::net::{UnixListener, UnixStream};
use std::time::{Duration, Instant};

use serde_json::Value;

use super::keeper::Keeper;
use super::support::{running_below, still_running, two_files};
use crate::asking::path_with_tsrs;

/// The outcome that `code-belt` printed on standard output, as JSON.
fn printed(output: &std::process::Output) -> Value {
    serde_json::from_slice(&output.stdout).expect("the outcome is JSON")
}

/// A keeper that admits one question at once, after one question has been answered, and a caller
/// that holds its one slot: it connects and sends no question, so the slot is held until it closes.
fn keeper_with_its_slot_held(root: &std::path::Path) -> (Keeper, UnixStream) {
    let keeper = Keeper::with_inflight("4", "1");
    assert_eq!(keeper.ask(root)["kind"], "answered");
    // The thread of the first question gives its slot back just after its answer is written.
    std::thread::sleep(Duration::from_millis(200));
    let holder = UnixStream::connect(keeper.folder().join("keeper.sock")).expect("connect");
    (keeper, holder)
}

/// A keeper of the default limits with one question answered, and the process ids of the kept
/// servers that run below it.
fn keeper_with_a_kept_server(root: &std::path::Path) -> (Keeper, Vec<u32>) {
    let keeper = Keeper::new("4");
    assert_eq!(keeper.ask(root)["kind"], "answered");
    let servers = running_below(keeper.pid());
    assert!(
        !servers.is_empty(),
        "a kept server runs before the keeper is asked to end"
    );
    (keeper, servers)
}

/// The caller that holds the slot sends nothing, so the keeper gives up on it after five seconds.
#[test]
fn a_question_past_the_limit_in_flight_waits_for_its_turn() {
    let root = two_files();
    let (keeper, holder) = keeper_with_its_slot_held(root.path());
    let servers = running_below(keeper.pid());
    let started = Instant::now();
    let answered = printed(&keeper.command(root.path()).output().expect("run code"));
    assert_eq!(answered["kind"], "answered", "{answered}");
    assert!(
        started.elapsed() > Duration::from_secs(1),
        "the slot was held when the question came"
    );
    assert_eq!(
        running_below(keeper.pid()),
        servers,
        "it is answered by the same server"
    );
    drop(holder);
}

#[test]
fn the_server_of_a_deleted_workspace_ends_and_that_of_another_stays() {
    let gone = two_files();
    let stays = two_files();
    let (keeper, servers) = keeper_with_a_kept_server(gone.path());
    assert_eq!(keeper.ask(stays.path())["kind"], "answered");
    gone.close().expect("the workspace is deleted");
    assert_eq!(
        still_running(&servers, Duration::from_secs(10)),
        Vec::<u32>::new(),
        "the server of the deleted workspace"
    );
    assert!(
        !running_below(keeper.pid()).is_empty(),
        "the server of the other workspace runs"
    );
}

#[test]
fn a_socket_that_nobody_listens_on_is_replaced_and_the_question_is_answered() {
    let root = two_files();
    let keeper = Keeper::new("4");
    // A keeper that was killed leaves its socket file behind, and nothing listens on it.
    drop(UnixListener::bind(keeper.folder().join("keeper.sock")).expect("a stale socket"));
    let outcome = keeper.ask(root.path());
    assert_eq!(outcome["kind"], "answered", "{outcome}");
    assert!(
        keeper.folder().join("keeper.pid").is_file(),
        "a keeper replaced the stale socket and wrote its process id"
    );
}

/// Node refuses to start in a folder that is gone, so a keeper that stayed in the first caller's
/// folder could start no Python server once that folder was deleted.
#[test]
fn a_keeper_serves_other_workspaces_after_the_folder_of_its_first_caller_is_deleted() {
    let first = two_files();
    let keeper = Keeper::new("4");
    assert_eq!(keeper.ask(first.path())["kind"], "answered");
    drop(first);
    let second = tempfile::tempdir().expect("a temporary folder");
    std::fs::write(
        second.path().join("tool.py"),
        "def greet() -> str:\n    return \"hello\"\n\n\nprint(greet())\n",
    )
    .expect("a Python file");
    let answer = printed(
        &keeper
            .asking(second.path(), "tool.py#greet")
            .output()
            .expect("run code"),
    );
    assert_eq!(
        answer["value"]["references"].as_array().map(Vec::len),
        Some(1),
        "{answer}"
    );
}

#[test]
fn a_term_signal_drains_the_keeper_and_settles_its_servers_before_it_ends() {
    let root = two_files();
    let (keeper, servers) = keeper_with_a_kept_server(root.path());
    let started = Instant::now();
    keeper.terminate();
    let alive = still_running(&[keeper.pid()], Duration::from_secs(5));
    println!(
        "the keeper ended {} ms after SIGTERM, with the servers {servers:?}",
        started.elapsed().as_millis()
    );
    assert!(alive.is_empty(), "the keeper still runs 5 s after SIGTERM");
    let left = still_running(&servers, Duration::from_secs(2));
    assert!(left.is_empty(), "servers outlived the keeper: {left:?}");
    assert!(!keeper.folder().join("keeper.sock").exists());
    assert!(!keeper.folder().join("keeper.pid").exists());
}

#[test]
fn a_call_starts_no_keeper() {
    let root = two_files();
    let keeper = Keeper::new("4");
    let output = crate::asking::command()
        .args([
            "refs",
            "src/greet.ts#greet",
            "--json",
            "--sessions",
            "call",
            "--workspace",
        ])
        .arg(root.path())
        .env("PATH", path_with_tsrs())
        .env("CODE_BELT_KEEPER_DIR", keeper.folder())
        .output()
        .expect("run code");
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let left: Vec<_> = std::fs::read_dir(keeper.folder())
        .expect("the keeper folder")
        .collect();
    assert!(left.is_empty(), "a call started a keeper: {left:?}");
}

#[test]
fn a_status_names_each_kept_server_and_the_limits_of_its_keeper() {
    let root = two_files();
    let keeper = Keeper::new("4");
    assert_eq!(keeper.ask(root.path())["kind"], "answered");
    let status = printed(&keeper.session("status").output().expect("run code"));
    assert_eq!(status["kind"], "answered", "{status}");
    let servers = status["value"]["servers"].as_array().expect("the servers");
    assert_eq!(servers.len(), 1, "{status}");
    assert_eq!(
        servers[0]["workspace"],
        root.path().to_string_lossy().as_ref(),
        "{status}"
    );
    assert_eq!(
        servers[0]["state"],
        serde_json::json!({ "kind": "idle", "running": true }),
        "{status}"
    );
    assert_eq!(status["value"]["cap"], 4, "{status}");
    assert_eq!(status["value"]["inflightLimit"], 8, "{status}");
}

#[test]
fn a_stop_reaps_the_current_workspace_and_preserves_the_other_workspace() {
    let root = two_files();
    let (keeper, servers) = keeper_with_a_kept_server(root.path());
    let other = two_files();
    assert_eq!(keeper.ask(other.path())["kind"], "answered");

    let stopped = printed(&keeper.stop(root.path()).output().expect("run code"));
    assert_eq!(stopped["kind"], "answered", "{stopped}");
    assert_eq!(
        stopped["value"]["sessions"],
        serde_json::json!([{
            "workspace": root.path().to_string_lossy(),
            "settlement": { "kind": "reaped" },
        }]),
        "{stopped}"
    );
    let left = still_running(&servers, Duration::from_secs(2));
    assert!(left.is_empty(), "a server outlived its stop: {left:?}");
    let status = printed(&keeper.session("status").output().expect("run code"));
    assert_eq!(
        status["value"]["servers"],
        serde_json::json!([{
            "workspace": other.path().to_string_lossy(),
            "state": { "kind": "idle", "running": true },
        }]),
        "{status}"
    );
}

#[test]
fn a_status_and_a_stop_start_no_keeper_and_answer_that_nothing_runs() {
    let keeper = Keeper::new("4");
    let status = printed(&keeper.session("status").output().expect("run code"));
    assert_eq!(status["kind"], "answered", "{status}");
    assert_eq!(
        status["value"]["servers"],
        Value::Array(Vec::new()),
        "{status}"
    );
    let stopped = printed(&keeper.session("stop").output().expect("run code"));
    assert_eq!(stopped["kind"], "answered", "{stopped}");
    assert_eq!(
        stopped["value"]["sessions"],
        Value::Array(Vec::new()),
        "{stopped}"
    );
    let left: Vec<_> = std::fs::read_dir(keeper.folder())
        .expect("the keeper folder")
        .collect();
    assert!(left.is_empty(), "a control started a keeper: {left:?}");
}

#[test]
fn a_control_past_the_limit_in_flight_is_unavailable_and_says_so() {
    let root = two_files();
    let (keeper, holder) = keeper_with_its_slot_held(root.path());
    let refused = printed(&keeper.session("status").output().expect("run code"));
    assert_eq!(refused["kind"], "unavailable", "{refused}");
    let what = refused["missing"]["what"].as_str().unwrap_or_default();
    assert!(
        what.contains("is at its limit of 1 questions in flight"),
        "{refused}"
    );
    drop(holder);
}
