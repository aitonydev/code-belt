//! A kept language server belongs to the keeper's control group, outside its first caller.

use crate::keep::assert_keeper_refusal;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

use rustix::io::Errno;

use super::keeper::Keeper;
use super::support::{running_below, still_running, two_files};

#[test]
fn an_explicit_keeper_from_a_different_executable_receives_no_question() {
    let root = two_files();
    let keeper = Keeper::new("1");
    let programs = tempfile::tempdir().expect("different executable folder");
    let copied = programs.path().join("other-code");
    fs::copy(crate::asking::binary(), &copied).expect("copy exact executable bytes into a distinct file instance");
    let mut launcher = std::process::Command::new(&copied)
        .arg("keep")
        .env("CODE_BELT_KEEPER_DIR", keeper.folder())
        .env("CODE_BELT_KEEPER_IDLE_SECONDS", "60")
        .spawn()
        .expect("start the controlled different keeper");
    let started = Instant::now();
    while !keeper.folder().join("keeper.pid").is_file() {
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "controlled keeper did not start"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    let output = keeper
        .command(root.path())
        .output()
        .expect("ask the configured endpoint");
    assert_keeper_refusal(&output, "keeper_image_mismatch");
    assert!(
        running_below(keeper.pid()).is_empty(),
        "no provider was started for the rejected question"
    );
    keeper.terminate();
    assert!(launcher.wait().expect("reap controlled keeper").success());
}

#[test]
fn a_keeper_keeps_its_temporary_folder_when_the_folder_of_its_first_caller_is_deleted() {
    let root = two_files();
    let keeper = Keeper::new("1");
    let cache = tempfile::tempdir().expect("a cache folder");
    let callers = tempfile::tempdir().expect("the caller's temporary folder");
    let output = keeper
        .command(root.path())
        .env("XDG_CACHE_HOME", cache.path())
        .env("TMPDIR", callers.path())
        .output()
        .expect("ask the first question");
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    callers
        .close()
        .expect("the caller's temporary folder is deleted");
    let folders: Vec<_> = running_below(keeper.pid())
        .into_iter()
        .map(temporary_folder)
        .collect();
    assert!(!folders.is_empty(), "the keeper holds a server");
    for folder in &folders {
        assert!(folder.starts_with(cache.path()), "{}", folder.display());
        assert!(folder.is_dir(), "{} is gone", folder.display());
    }
    keeper.terminate();
    let started = Instant::now();
    while folders.iter().any(|folder| folder.exists()) {
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "the keeper left its temporary folder"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// The `TMPDIR` that the process `pid` was started with.
fn temporary_folder(pid: u32) -> PathBuf {
    let environment = fs::read(format!("/proc/{pid}/environ")).expect("the environment of a server");
    let value = environment
        .split(|byte| *byte == 0)
        .find_map(|entry| entry.strip_prefix(b"TMPDIR="))
        .expect("a server has a temporary folder");
    PathBuf::from(std::str::from_utf8(value).expect("a path in UTF-8"))
}

#[test]
fn the_keeper_and_its_provider_do_not_share_the_first_callers_control_group() {
    let root = two_files();
    let keeper = Keeper::new("1");
    let caller = keeper
        .command(root.path())
        .env("CODE_BELT_KEEPER_MEMORY_BYTES", "2147483648")
        .stdout(Stdio::piped())
        .spawn()
        .expect("start the first kept caller");
    let caller_group = control_group(caller.id());
    let output = caller.wait_with_output().expect("collect the first caller");
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let pid = keeper.pid();
    let scope = ScopeSample::observe(pid, keeper.folder());
    let providers = running_below(pid);
    let provider_groups: Vec<_> = providers.iter().map(|pid| control_group(*pid)).collect();
    let stop = keeper
        .session("stop")
        .arg("--workspace")
        .arg(root.path())
        .output()
        .expect("stop the kept provider");
    keeper.terminate();
    let owned: Vec<_> = std::iter::once(pid)
        .chain(providers.iter().copied())
        .collect();
    assert_eq!(
        still_running(&owned, Duration::from_secs(10)),
        Vec::<u32>::new()
    );
    assert!(stop.status.success(), "{stop:?}");
    assert_ne!(
        scope.group, caller_group,
        "the keeper inherited its first caller's memory limit"
    );
    assert!(
        !scope
            .group
            .starts_with(&format!("{}/", caller_group.trim_end_matches('/'))),
        "the keeper must also be outside the caller's subtree"
    );
    assert_scope_empty(&scope.group);
    assert_eq!(
        Path::new(&scope.group).parent().and_then(Path::file_name),
        Some(std::ffi::OsStr::new("app.slice"))
    );
    assert_eq!(scope.memory_max_bytes.trim(), "2147483648");
    assert!(
        !keeper.folder().join("keeper.unit").exists(),
        "verified drain removes its unit marker"
    );
    assert_eq!(providers.len(), 1, "one kept language provider");
    for group in provider_groups {
        assert_eq!(group, scope.group);
    }
}

/// The environment of a caller that no user manager answers.
fn without_a_user_manager(command: &mut std::process::Command, keeper: &Keeper) {
    command.env("XDG_RUNTIME_DIR", keeper.folder()).env(
        "DBUS_SESSION_BUS_ADDRESS",
        format!("unix:path={}/absent-bus", keeper.folder().display()),
    );
}

#[test]
fn a_keeper_without_a_user_manager_holds_itself_and_serves_the_next_question() {
    let root = two_files();
    let keeper = Keeper::new("1");
    let ask = || {
        let mut command = keeper.command(root.path());
        without_a_user_manager(&mut command, &keeper);
        command.output().expect("ask without a user manager")
    };
    let first = ask();
    assert_eq!(first.status.code(), Some(0), "{first:?}");
    let pid = keeper.pid();
    let providers = running_below(pid);
    assert_eq!(providers.len(), 1, "one kept language provider");
    assert!(keeper.folder().join("keeper.own").is_file());
    assert_eq!(ask().stdout, first.stdout);
    assert_eq!(
        running_below(pid),
        providers,
        "the second question reuses the provider"
    );
    keeper.terminate();
    let owned: Vec<_> = std::iter::once(pid).chain(providers).collect();
    assert_eq!(
        still_running(&owned, Duration::from_secs(10)),
        Vec::<u32>::new()
    );
    assert!(!keeper.folder().join("keeper.own").exists());
}

#[test]
fn a_keeper_that_holds_itself_ends_its_session_over_the_memory_ceiling() {
    let root = two_files();
    let keeper = Keeper::new("1");
    let mut command = keeper.command(root.path());
    without_a_user_manager(&mut command, &keeper);
    let ended = command
        .env("CODE_BELT_KEEPER_MEMORY_BYTES", "1")
        .output()
        .expect("ask over the ceiling");
    assert!(
        ended.status.code().is_some(),
        "the caller always gets an ending: {ended:?}"
    );
    let pid = keeper.pid();
    let started = Instant::now();
    while !running_below(pid).is_empty() {
        assert!(
            started.elapsed() < Duration::from_secs(20),
            "the provider outlived the memory ceiling"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
    keeper.terminate();
}

#[test]
fn an_invalid_keeper_memory_ceiling_and_a_foreign_record_start_no_keeper() {
    let root = two_files();
    let keeper = Keeper::new("1");
    for value in ["0", "", "unbounded"] {
        let output = keeper
            .command(root.path())
            .env("CODE_BELT_KEEPER_MEMORY_BYTES", value)
            .output()
            .expect("ask with an invalid ceiling");
        assert_keeper_refusal(&output, "positive integer");
        assert!(!keeper.folder().join("keeper.pid").exists());
        assert!(!keeper.folder().join("keeper.unit").exists());
    }
    let marker = keeper.folder().join("keeper.unit");
    fs::write(&marker, "unrelated.scope\n").expect("plant a foreign unit record");
    fs::set_permissions(&marker, fs::Permissions::from_mode(0o600)).expect("make the record private");
    let output = keeper
        .command(root.path())
        .output()
        .expect("ask with a foreign record");
    assert_keeper_refusal(&output, "record disagrees");
    assert_eq!(
        fs::read_to_string(marker).expect("preserved foreign record"),
        "unrelated.scope\n"
    );
    assert!(!keeper.folder().join("keeper.pid").exists());
}

#[test]
fn an_existing_listener_without_owned_unit_evidence_receives_no_question() {
    use std::io::Read;
    use std::os::unix::net::UnixListener;
    let root = two_files();
    let keeper = Keeper::new("1");
    let listener = UnixListener::bind(keeper.folder().join("keeper.sock")).expect("an unqualified listener");
    listener
        .set_nonblocking(true)
        .expect("bound the observation");
    let output = keeper
        .command(root.path())
        .output()
        .expect("ask with an unqualified listener");
    assert_keeper_refusal(&output, "keeper_isolation_unavailable");
    let (mut stream, _) = listener.accept().expect("the connection was checked");
    stream
        .set_read_timeout(Some(Duration::from_secs(1)))
        .expect("bound the read");
    assert_eq!(
        stream
            .read(&mut [0; 1])
            .expect("the refused caller closed its connection"),
        0,
        "no question reaches an unqualified keeper"
    );
    assert!(!keeper.folder().join("keeper.pid").exists());
}

pub(super) fn assert_scope_empty(group: &str) {
    let started = Instant::now();
    loop {
        let members = fs::read_to_string(format!("/sys/fs/cgroup{group}/cgroup.procs"));
        // A group that is removed between the opening and the reading of its file answers ENODEV.
        let gone = [Errno::NOENT, Errno::NODEV].map(|errno| Some(errno.raw_os_error()));
        if members.as_ref().is_ok_and(|text| text.trim().is_empty())
            || members
                .as_ref()
                .is_err_and(|error| gone.contains(&error.raw_os_error()))
        {
            return;
        }
        assert!(members.is_ok(), "cannot observe owned scope: {members:?}");
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "owned scope remains populated: {members:?}"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[derive(Debug)]
pub(super) struct ScopeSample {
    pub(super) group: String,
    memory_max_bytes: String,
}

impl ScopeSample {
    pub(super) fn observe(pid: u32, folder: &Path) -> Self {
        let group = control_group(pid);
        let unit = fs::read_to_string(folder.join("keeper.unit")).expect("the prelaunch unit record");
        assert_eq!(
            Path::new(&group).file_name(),
            Some(std::ffi::OsStr::new(unit.trim())),
            "the process must occupy its recorded scope"
        );
        let memory_max_bytes =
            fs::read_to_string(format!("/sys/fs/cgroup{group}/memory.max")).expect("the native memory ceiling");
        Self { group, memory_max_bytes }
    }
}

fn control_group(pid: u32) -> String {
    fs::read_to_string(format!("/proc/{pid}/cgroup"))
        .expect("native process membership")
        .lines()
        .find_map(|line| line.strip_prefix("0::"))
        .expect("unified control group")
        .to_owned()
}
