//! The kept sessions of `code-belt serve`'s command line: four agents share one session, the cap holds,
//! a kill of the keeper leaves no server, and a cancelled or interrupted question ends in its keeper.

use std::os::unix::fs::PermissionsExt;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tempfile::TempDir;

use super::keeper::{Keeper, still_running_count, wait_for_keeper_connection};
use super::support::{Server, greet_request, running_below, runs, slow_workspace, still_running, two_files};
use crate::asking::{assert_pinned_tsrs, code};

#[test]
#[expect(
    clippy::needless_collect,
    reason = "the four agents must all start before the first is awaited, so that they ask at once"
)]
fn four_agents_in_one_workspace_use_one_kept_session_and_a_kill_of_the_keeper_leaves_no_server() {
    assert_pinned_tsrs();
    let root = two_files();
    let keeper = Keeper::new("4");
    let agents: Vec<Child> = (0..4)
        .map(|_| {
            keeper
                .command(root.path())
                .stdout(Stdio::piped())
                .spawn()
                .expect("start an agent's code")
        })
        .collect();
    let answers: Vec<Value> = agents
        .into_iter()
        .map(|agent| {
            let output = agent.wait_with_output().expect("the agent's code ends");
            assert_eq!(output.status.code(), Some(0), "{output:?}");
            serde_json::from_slice(&output.stdout).expect("the outcome is JSON")
        })
        .collect();
    let keeper_pid = keeper.pid();
    let servers = running_below(keeper_pid);
    println!("the keeper {keeper_pid} holds the servers {servers:?} for four agents");
    assert_eq!(servers.len(), 1);
    // One question through three surfaces: the command line alone, kept, and serve.
    let alone = code(root.path(), &["refs", "src/greet.ts#greet", "--json"]);
    let alone: Value = serde_json::from_slice(&alone.stdout).expect("the outcome is JSON");
    let mut server = Server::start(root.path(), &[]);
    let from_serve = server.ask("refs", &greet_request());
    assert_eq!(alone["kind"], "answered", "{alone}");
    for answer in &answers {
        assert_eq!(answer, &alone);
    }
    assert_eq!(from_serve["result"], alone);

    keeper.kill();
    let left = still_running(&servers, Duration::from_secs(5));
    println!("after the kill of the keeper {keeper_pid}, of {servers:?} these still run: {left:?}");
    assert_eq!(left, Vec::<u32>::new());
    assert!(!runs(keeper_pid));
    // The socket of the killed keeper is left behind; the next caller starts a new keeper.
    let marker = keeper.folder().join("keeper.pid");
    let reader = std::fs::File::open(&marker).expect("open the previous record");
    assert_eq!(keeper.ask(root.path()), alone);
    assert_ne!(keeper.pid(), keeper_pid);
    let previous = std::io::read_to_string(reader).expect("previous snapshot");
    assert_eq!(previous, keeper_pid.to_string());
    assert_eq!(
        marker.metadata().expect("new record").permissions().mode() & 0o077,
        0
    );
}

#[test]
fn four_workspaces_stay_under_the_cap_of_the_keeper() {
    assert_pinned_tsrs();
    let keeper = Keeper::new("2");
    let roots: Vec<TempDir> = (0..4).map(|_| two_files()).collect();
    let mut most = 0;
    for root in &roots {
        assert_eq!(keeper.ask(root.path())["kind"], "answered");
        // The session that was used longest ago ends when the third one starts.
        let servers = still_running_count(keeper.pid(), 2);
        most = most.max(servers);
    }
    println!("four workspaces, cap 2: at most {most} servers ran under the keeper");
    assert_eq!(most, 2);
}

#[test]
fn a_kept_session_answers_ten_questions_with_one_server_and_its_peak_memory_is_reported() {
    assert_pinned_tsrs();
    let root = two_files();
    let keeper = Keeper::new("4");
    let first = keeper.ask(root.path());
    let servers = running_below(keeper.pid());
    for _ in 1..10 {
        assert_eq!(keeper.ask(root.path()), first);
    }
    assert_eq!(running_below(keeper.pid()), servers);
    assert_eq!(servers.len(), 1);
    let status = std::fs::read_to_string(format!("/proc/{}/status", servers[0])).expect("status");
    let peak = status
        .lines()
        .find(|line| line.starts_with("VmHWM:"))
        .expect("the peak resident memory");
    println!("the kept server {} after ten questions: {peak}", servers[0]);
}

#[test]
fn reach_starts_a_kept_provider_only_for_a_symbol_change() {
    let root = two_files();
    let keeper = Keeper::new("4");
    let file = keeper
        .question(root.path(), &["reach", "--file", "src/greet.ts"])
        .output()
        .expect("reach a changed file");
    assert!(matches!(file.status.code(), Some(0 | 2)), "{file:?}");
    assert_eq!(running_below(keeper.pid()), Vec::<u32>::new());

    let words = [
        "reach",
        "--symbol",
        "src/greet.ts#greet",
        "--depth",
        "direct",
    ];
    let first = keeper
        .question(root.path(), &words)
        .output()
        .expect("reach a changed symbol");
    assert!(matches!(first.status.code(), Some(0 | 2)), "{first:?}");
    let servers = running_below(keeper.pid());
    assert_eq!(servers.len(), 1);
    let repeated = keeper
        .question(root.path(), &words)
        .output()
        .expect("repeat the symbol question");
    let call = code(
        root.path(),
        &[
            "reach",
            "--symbol",
            "src/greet.ts#greet",
            "--depth",
            "direct",
            "--json",
        ],
    );
    assert_eq!(first.status.code(), call.status.code());
    assert_eq!(first.stdout, call.stdout);
    assert_eq!(first.stdout, repeated.stdout);
    assert_eq!(running_below(keeper.pid()), servers);
    keeper.terminate();
}

#[test]
fn an_interrupted_kept_question_exits_130_stops_in_the_keeper_and_the_session_answers_the_next() {
    assert_pinned_tsrs();
    let root = slow_workspace();
    let keeper = Keeper::new("4");
    // Compare warm questions; a cold baseline can conceal a keeper that ignores disconnect.
    assert_eq!(keeper.ask(root.path())["kind"], "answered");
    let servers = running_below(keeper.pid());
    // A keeper that ignored the interrupt would finish the whole question first, every time. A stall
    // of the machine delays one attempt, so one attempt in time is the proof; the server must be the
    // same after each.
    let in_time = (0..3).any(|_| {
        let took = interrupt_then_ask(&keeper, root.path());
        assert_eq!(running_below(keeper.pid()), servers);
        let started = Instant::now();
        assert_eq!(keeper.ask(root.path())["kind"], "answered");
        let full = started.elapsed();
        println!("kept: interrupted and answered the next in {took:?}; the whole question took {full:?}");
        took < full * 7 / 10
    });
    assert!(in_time, "the next question waited for the interrupted one");
    keeper.kill();
    assert_eq!(
        still_running(&servers, Duration::from_secs(5)),
        Vec::<u32>::new()
    );
}

/// Interrupts a question once its caller has reached the keeper, asks a short one, and returns how
/// long both took.
fn interrupt_then_ask(keeper: &Keeper, root: &std::path::Path) -> Duration {
    let caller = keeper
        .command(root)
        .stdout(Stdio::piped())
        .spawn()
        .expect("start code");
    let started = Instant::now();
    wait_for_keeper_connection(caller.id());
    let interrupted = Command::new("kill")
        .args(["-INT", &caller.id().to_string()])
        .status()
        .expect("run kill");
    assert!(interrupted.success());
    let output = caller.wait_with_output().expect("code ends");
    assert_eq!(output.status.code(), Some(130), "{output:?}");
    let outcome: Value = serde_json::from_slice(&output.stdout).expect("the outcome is JSON");
    assert_eq!(outcome, json!({ "kind": "cancelled" }));
    let next = keeper
        .asking(root, "src/main.ts#line")
        .output()
        .expect("run code");
    assert_eq!(next.status.code(), Some(0), "{next:?}");
    started.elapsed()
}
