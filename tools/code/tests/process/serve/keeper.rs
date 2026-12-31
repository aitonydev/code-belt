//! The keeper of one test: a kept session in a folder of its own, killed when it is dropped.

use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

use serde_json::Value;
use tempfile::TempDir;

use super::support::running_below;
use crate::asking::path_with_tsrs;

/// The keeper of one test, in a folder of its own. Dropping it kills the keeper.
pub(super) struct Keeper {
    folder: TempDir,
    cap: &'static str,
    inflight: &'static str,
}

impl Keeper {
    pub(super) fn new(cap: &'static str) -> Self {
        Self::with_inflight(cap, "8")
    }

    /// A keeper that admits `inflight` questions at once. Its folder is made for this user alone, as
    /// the keeper makes its own: a folder that another user can write is refused.
    pub(super) fn with_inflight(cap: &'static str, inflight: &'static str) -> Self {
        Self {
            folder: tempfile::Builder::new()
                .permissions(std::fs::Permissions::from_mode(0o700))
                .tempdir()
                .expect("a folder for the keeper"),
            cap,
            inflight,
        }
    }

    pub(super) fn folder(&self) -> &Path {
        self.folder.path()
    }

    /// `code-belt refs` for `greet` in `root`, with the lifetime `kept`.
    pub(super) fn command(&self, root: &Path) -> Command {
        self.asking(root, "src/greet.ts#greet")
    }

    /// `code-belt session <verb>` with the environment of this keeper. It names no workspace.
    pub(super) fn session(&self, verb: &str) -> Command {
        let mut command = crate::asking::command();
        command
            .args(["session", verb, "--json"])
            .env("CODE_BELT_KEEPER_DIR", self.folder.path())
            .env("CODE_BELT_KEEPER_CAP", self.cap)
            .env("CODE_BELT_KEEPER_INFLIGHT", self.inflight)
            .env("CODE_BELT_KEEPER_IDLE_SECONDS", "60");
        command
    }

    pub(super) fn stop(&self, root: &Path) -> Command {
        let mut command = self.session("stop");
        command.current_dir(root);
        command
    }

    /// `code-belt refs` for `symbol` in `root`, with the lifetime `kept`.
    pub(super) fn asking(&self, root: &Path, symbol: &str) -> Command {
        self.question(root, &["refs", symbol])
    }

    pub(super) fn question(&self, root: &Path, words: &[&str]) -> Command {
        let mut command = crate::asking::command();
        command
            .args(words)
            .args(["--json", "--sessions", "kept", "--workspace"])
            .arg(root)
            .env("PATH", path_with_tsrs())
            .env("CODE_BELT_KEEPER_DIR", self.folder.path())
            .env("CODE_BELT_KEEPER_CAP", self.cap)
            .env("CODE_BELT_KEEPER_INFLIGHT", self.inflight)
            .env("CODE_BELT_KEEPER_IDLE_SECONDS", "60");
        command
    }

    pub(super) fn ask(&self, root: &Path) -> Value {
        let output = self.command(root).output().expect("run code");
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        serde_json::from_slice(&output.stdout).expect("the outcome is JSON")
    }

    pub(super) fn pid(&self) -> u32 {
        std::fs::read_to_string(self.folder.path().join("keeper.pid"))
            .expect("the keeper writes its process id")
            .trim()
            .parse()
            .expect("a process id")
    }

    pub(super) fn kill(&self) {
        self.signal("KILL");
    }

    /// Sends the termination signal, which the keeper answers with its drain.
    pub(super) fn terminate(&self) {
        self.signal("TERM");
    }

    fn signal(&self, name: &str) {
        let sent = Command::new("kill")
            .args([format!("-{name}"), self.pid().to_string()])
            .status()
            .expect("run kill");
        assert!(sent.success());
    }
}

impl Drop for Keeper {
    fn drop(&mut self) {
        if let Ok(pid) = std::fs::read_to_string(self.folder.path().join("keeper.pid")) {
            let _ = Command::new("kill").args(["-KILL", pid.trim()]).status();
        }
    }
}

/// How many servers run below the keeper, once at most `cap` do or two seconds have passed. An
/// ended server takes a moment to be collected.
pub(super) fn still_running_count(keeper: u32, cap: usize) -> usize {
    let started = Instant::now();
    loop {
        let count = running_below(keeper).len();
        if count <= cap || started.elapsed() > Duration::from_secs(2) {
            return count;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// A connected socket proves that the caller has installed cancellation and entered the
/// keeper request. The host registers signal flags, which create no socket of their own.
pub(super) fn wait_for_keeper_connection(pid: u32) {
    // A process inherits the sockets of its parent, and those are no connection to the keeper.
    let inherited = sockets("self");
    let started = Instant::now();
    while sockets(&pid.to_string()).is_subset(&inherited) {
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "the caller never connected to its keeper"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn sockets(process: &str) -> std::collections::BTreeSet<std::path::PathBuf> {
    std::fs::read_dir(format!("/proc/{process}/fd"))
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .filter_map(|fd| std::fs::read_link(fd.path()).ok())
        .filter(|path| path.to_string_lossy().starts_with("socket:["))
        .collect()
}
