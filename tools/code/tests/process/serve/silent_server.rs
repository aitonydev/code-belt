//! The silent server of the process tests: a `tsrs` that reads what it is sent and never answers,
//! so that a question holds its session for as long as its request bound. A test that needs a
//! question in flight starts one with `SilentQuestion`, and ends it with `end`.

use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Command, Output};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use tempfile::TempDir;

use super::keeper::Keeper;
use super::support::running_below;

/// A question in flight on the silent server. The question holds its kept session, since the server
/// never answers it, until `end` ends the keeper, its servers and the question.
pub(super) struct SilentQuestion {
    pub(super) keeper: Keeper,
    /// The folder of the silent server. The `tsrs` runs from it, so it lives as long as the question.
    silent: TempDir,
    asking: JoinHandle<std::io::Result<Output>>,
    /// The process ids of the servers that run for the question.
    pub(super) servers: Vec<u32>,
}

impl SilentQuestion {
    /// Starts `greet` in `root` on the silent server, and waits until a server runs for it.
    pub(super) fn start(root: &Path) -> Self {
        let silent = silent_server();
        let keeper = Keeper::new("4");
        let mut question = keeper.asking(root, "src/greet.ts#greet");
        route_to_silent_server(&mut question, &silent);
        // The question holds its session while it waits for an answer that the silent server never writes.
        let asking = std::thread::spawn(move || question.output());
        let servers = a_server_runs_below(&keeper);
        wait_for_provider_start(&silent);
        Self { keeper, silent, asking, servers }
    }

    /// A request routed through the same silent provider and keeper.
    pub(super) fn asking(&self, root: &Path) -> Command {
        let mut asking = self.keeper.asking(root, "src/greet.ts#greet");
        route_to_silent_server(&mut asking, &self.silent);
        asking
    }

    /// The provider process ids recorded by the independent launch marker.
    pub(super) fn provider_pids(&self) -> Vec<u32> {
        provider_pids(&self.silent)
    }

    /// Ends this keeper and every provider process this fixture started, then joins its question.
    pub(super) fn end(self) {
        let mut servers = self.servers.clone();
        servers.extend(running_below(self.keeper.pid()));
        servers.sort_unstable();
        servers.dedup();
        self.keeper.kill();
        for server in servers {
            let _ = Command::new("kill")
                .args(["-KILL", &server.to_string()])
                .status();
        }
        let _ = self.asking.join();
    }
}

/// A folder holding a `tsrs` that reads what it is sent and never writes an answer. Its standard
/// output stays open, so the session does not see the server end; it ends when its input closes.
fn silent_server() -> TempDir {
    let folder = tempfile::tempdir().expect("a folder for the silent server");
    let starts = folder.path().join("starts");
    std::fs::create_dir(&starts).expect("a provider-start marker folder");
    let script = folder.path().join("tsrs");
    std::fs::write(
        &script,
        "#!/bin/sh\n: > \"${0%/*}/starts/$$\"\nwhile read -r _line; do :; done\n",
    )
    .expect("write the silent server");
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).expect("make the silent server run");
    folder
}

/// Routes one request through the silent server and its private start-marker folder.
fn route_to_silent_server(command: &mut Command, silent: &TempDir) {
    command.env("PATH", path_with_the_silent_server(silent));
}

/// The search path with the silent server's folder first, so that a question starts it.
fn path_with_the_silent_server(silent: &TempDir) -> std::ffi::OsString {
    let mut paths = vec![silent.path().to_path_buf()];
    paths.extend(std::env::split_paths(
        &std::env::var_os("PATH").unwrap_or_default(),
    ));
    std::env::join_paths(paths).expect("a search path")
}

/// The process id of the keeper, once it has written it.
fn keeper_pid(keeper: &Keeper) -> Option<u32> {
    std::fs::read_to_string(keeper.folder().join("keeper.pid"))
        .ok()?
        .trim()
        .parse()
        .ok()
}

/// Waits, within a bound, until a server runs below the keeper: a question has started it by then.
/// Returns the process ids of the servers that run.
fn a_server_runs_below(keeper: &Keeper) -> Vec<u32> {
    let started = Instant::now();
    loop {
        let servers = keeper_pid(keeper).map_or_else(Vec::new, running_below);
        if !servers.is_empty() {
            return servers;
        }
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "no server ran for the question"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// The provider process ids recorded by the silent server before it waits for a reply.
fn provider_pids(silent: &TempDir) -> Vec<u32> {
    let starts = std::fs::read_dir(silent.path().join("starts")).expect("the provider-start markers");
    let mut pids: Vec<u32> = starts
        .map(|entry| {
            entry
                .expect("a provider-start marker")
                .file_name()
                .into_string()
                .expect("a provider pid marker name")
                .parse()
                .expect("a provider process id")
        })
        .collect();
    pids.sort_unstable();
    pids
}

/// Waits for the silent provider's explicit launch marker.
fn wait_for_provider_start(silent: &TempDir) {
    let started = Instant::now();
    loop {
        if !provider_pids(silent).is_empty() {
            return;
        }
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "the silent provider did not write its start marker"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}
