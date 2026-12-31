//! The servers that the keeper lends, with real child processes in place of language servers.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use ait_process::ChildCommand;
use tempfile::TempDir;

use super::super::table::State;
use super::super::{Lease, Servers};
use crate::provider::{LOAD_BOUND, Language, Provider};
use crate::session::{Budget, Session, Settlement};
use crate::{Admission, Code, Ending, SessionPolicy};

/// Reads what it is sent until its input ends.
const PATIENT: &str = "import sys\nsys.stdin.buffer.read()";

/// Ends at once and leaves a child that holds its output, until the file `release` is there.
const LEAVES_A_CHILD: &str = "import os,time\npid=os.fork()\nif pid:\n    while not os.path.exists('ready'):\n        time.sleep(.01)\n    os._exit(7)\nos.setsid()\nos.close(0)\nopen('ready','w').close()\nuntil=time.monotonic()+20\nwhile time.monotonic()<until and not os.path.exists('release'):\n    time.sleep(.01)";

fn folder() -> TempDir {
    tempfile::tempdir().expect("a workspace folder")
}

/// Puts an idle server that runs `script` in the table.
fn idle(servers: &Servers, home: &Path, script: &str) {
    let command = ChildCommand {
        program: "/usr/bin/python3".into(),
        args: vec!["-c".into(), script.into()],
        cwd: home.to_path_buf(),
        environment: std::collections::BTreeMap::from([("PATH".into(), "/usr/bin:/bin".into())]),
    };
    let session = Session::of_child(command).expect("the child of the test starts");
    if script == LEAVES_A_CHILD {
        wait_until(|| home.join("ready").is_file());
    }
    let provider = Provider::with_session_for_test(home, session, Language::TypeScript);
    let program = Language::TypeScript.profile().name;
    let state = State::Idle(Box::new(provider));
    servers.lock().add(home, program, state);
}

fn wait_until(done: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !done() {
        assert!(Instant::now() < deadline, "not in time");
        thread::sleep(Duration::from_millis(5));
    }
}

fn question(servers: &Arc<Servers>, root: &Path) -> Code {
    Code::open(&Admission { workspace: root.to_path_buf(), sessions: SessionPolicy::Call })
        .expect("the workspace opens")
        .sharing(Arc::clone(servers))
}

fn lease(code: &Code) -> Lease {
    code.lease(Language::TypeScript, LOAD_BOUND, &|| false)
        .expect("the server is lent")
}

/// A keeper with one idle server for `root`, and a question of that folder.
fn with_idle_server(root: &Path) -> (Arc<Servers>, Code) {
    let servers = Servers::of_the_keeper(4);
    idle(&servers, root, PATIENT);
    let question = question(&servers, root);
    (servers, question)
}

fn within(milliseconds: u64) -> Budget {
    Budget::after(Duration::from_millis(milliseconds))
}

fn homes(servers: &Servers) -> Vec<PathBuf> {
    servers
        .programs()
        .into_iter()
        .map(|(home, _)| home)
        .collect()
}

#[test]
fn a_server_in_use_comes_back_to_the_question_that_waits_for_it() {
    let root = folder();
    let (servers, holder) = with_idle_server(root.path());
    let held = lease(&holder);
    let waiting = thread::spawn({
        let (servers, root) = (Arc::clone(&servers), root.path().to_path_buf());
        move || lease(&question(&servers, &root)).give_back(true)
    });
    thread::sleep(Duration::from_millis(60));
    assert!(!waiting.is_finished(), "one question at a time");
    held.give_back(true);
    waiting.join().expect("the waiting question gets it");
    assert_eq!(servers.starts(), 0, "nobody started another");
}

#[test]
fn a_question_that_leaves_the_wait_takes_nothing() {
    let root = folder();
    let (servers, holder) = with_idle_server(root.path());
    let held = lease(&holder);
    let asked = Instant::now();
    let left = question(&servers, root.path()).lease(Language::TypeScript, LOAD_BOUND, &|| {
        asked.elapsed() > Duration::from_millis(50)
    });
    assert!(matches!(left, Err(Ending::Cancelled)));
    held.give_back(true);
    assert_eq!(homes(&servers), [root.path()]);
}

#[test]
fn a_stop_waits_for_the_question_and_the_server_ends_when_it_comes_back() {
    let root = folder();
    let (servers, holder) = with_idle_server(root.path());
    let held = lease(&holder);
    let in_use = Settlement::Unsettled("a question still used the session".to_owned());
    assert_eq!(
        servers.stop(Some(root.path()), within(60)),
        [(root.path().to_path_buf(), in_use)]
    );
    let refused = question(&servers, root.path()).lease(Language::TypeScript, LOAD_BOUND, &|| false);
    assert!(matches!(refused, Err(Ending::Refused(_))));

    held.give_back(true);
    assert_eq!(homes(&servers), Vec::<PathBuf>::new());
    assert_eq!(servers.stop(None, within(60)), []);
}

#[test]
fn a_server_ends_when_nobody_used_it_or_its_folder_is_gone() {
    let (kept, gone) = (folder(), folder());
    let servers = Servers::of_the_keeper(4);
    idle(&servers, kept.path(), PATIENT);
    idle(&servers, gone.path(), PATIENT);
    drop(gone);
    assert!(!servers.reap(Duration::from_secs(600)));
    assert_eq!(homes(&servers), [kept.path()]);
    assert!(servers.reap(Duration::ZERO));
}

#[test]
fn the_server_used_longest_ago_gives_its_place() {
    let (first, second, third) = (folder(), folder(), folder());
    let servers = Servers::of_the_keeper(2);
    idle(&servers, first.path(), PATIENT);
    idle(&servers, second.path(), PATIENT);
    lease(&question(&servers, first.path())).give_back(true);
    // The new server takes the place whether or not it starts on this machine.
    let _ = question(&servers, third.path()).lease(Language::TypeScript, LOAD_BOUND, &|| servers.starts() > 0);
    assert!(homes(&servers).contains(&first.path().to_path_buf()));
    assert!(!homes(&servers).contains(&second.path().to_path_buf()));
}

#[test]
fn a_process_that_is_not_gone_keeps_its_place_until_it_is() {
    let root = folder();
    let servers = Servers::of_the_keeper(1);
    idle(&servers, root.path(), LEAVES_A_CHILD);
    let left = servers.stop(None, within(200));
    assert!(
        matches!(&left[..], [(home, Settlement::Unsettled(_))] if home == root.path()),
        "{left:?}"
    );
    assert_eq!(servers.pending().len(), 1);

    let other = folder();
    let looked = Instant::now();
    assert!(!servers.reap(Duration::ZERO), "it is still there");
    assert!(
        looked.elapsed() < Duration::from_secs(1),
        "a look does not wait"
    );
    let asked = Instant::now();
    let refused = question(&servers, other.path()).lease(Language::TypeScript, LOAD_BOUND, &|| {
        asked.elapsed() > Duration::from_millis(100)
    });
    assert!(
        matches!(refused, Err(Ending::Cancelled)),
        "its place is taken"
    );

    std::fs::write(root.path().join("release"), b"").expect("release the child");
    wait_until(|| servers.reap(Duration::ZERO));
}
