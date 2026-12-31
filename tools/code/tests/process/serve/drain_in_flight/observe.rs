use super::fixture::WAIT;
use serde_json::Value;
use std::fs::{self, File};
use std::io::{BufRead, BufReader};
use std::os::fd::AsRawFd;
use std::os::unix::fs::MetadataExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

#[track_caller]
pub(super) fn await_observation<T>(mut observe: impl FnMut() -> Option<T>) -> T {
    let started = Instant::now();
    loop {
        if let Some(value) = observe() {
            return value;
        }
        assert!(
            started.elapsed() < WAIT,
            "the expected observation did not arrive"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

pub(super) fn answer(mut caller: BufReader<UnixStream>) -> Value {
    let mut line = String::new();
    caller.read_line(&mut line).expect("read the caller reply");
    serde_json::from_str(&line).expect("the admitted caller receives a typed reply")
}

pub(super) fn provider_identity(root: &Path, pid: u32, keeper: u32) -> File {
    let path = PathBuf::from(format!("/proc/{pid}"));
    assert_eq!(
        fs::read_link(path.join("cwd")).expect("provider workspace"),
        root
    );
    let identity = File::open(&path).expect("pin the provider's process directory");
    let stat = fs::read_to_string(pinned_stat(&identity)).expect("provider starts alive");
    let (_, fields) = stat.rsplit_once(')').expect("Linux process stat");
    let parent = fields.split_whitespace().nth(1).expect("provider parent");
    assert_eq!(
        parent,
        keeper.to_string(),
        "provider belongs to this keeper"
    );
    identity
}

pub(super) fn pinned_stat(process: &File) -> PathBuf {
    PathBuf::from(format!("/proc/self/fd/{}/stat", process.as_raw_fd()))
}

pub(super) struct ActiveRequest {
    pub(super) caller: BufReader<UnixStream>,
    pub(super) provider: File,
    pub(super) scope: super::super::keeper_cgroup::ScopeSample,
}

pub(super) fn socket_identity(path: &Path) -> (u64, u64) {
    let metadata = fs::symlink_metadata(path).expect("the keeper socket");
    (metadata.dev(), metadata.ino())
}

fn pinned_process_state(process: &File) -> Option<char> {
    let stat = fs::read_to_string(pinned_stat(process)).ok()?;
    let (_, fields) = stat.rsplit_once(')')?;
    fields.split_whitespace().next()?.chars().next()
}

/// A process that has been reaped, or whose proc directory has gone, is not running. Linux reports
/// that as a read error (ESRCH), so an error here reads as not running.
pub(super) fn pinned_process_is_running(process: &File) -> bool {
    matches!(pinned_process_state(process), Some(state) if state != 'Z' && state != 'X')
}
