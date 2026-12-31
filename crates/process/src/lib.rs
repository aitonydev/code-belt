//! Bounded child supervision. Callers own admission, decoding and redaction.
#![cfg(unix)]
use std::{
    collections::BTreeMap,
    ffi::OsString,
    fs::File,
    path::PathBuf,
    process::ExitStatus,
    time::{Duration, Instant},
};
pub mod clock;
mod image;
mod native;
mod persistent;
mod pipes;
pub mod program;
pub mod tool;
mod unit;
pub use image::{ExecutableInstance, executable_instance};
pub use native::NativeRunner;
pub use persistent::{ChildBounds, ChildCommand, ChildStop, OwnedChild, ReadProgress, Settlement, StartError};
pub use unit::{UserScope, spawn_detached, user_manager_argv, user_manager_runtime_dir};

/// Input is closed, supplied bytes, or an already opened file.
#[derive(Debug)]
pub enum Input {
    Closed,
    Bytes(Vec<u8>),
    File(File),
}

/// Explicit child configuration; the parent's environment is never inherited.
#[derive(Debug)]
pub struct Request {
    pub program: OsString,
    pub args: Vec<OsString>,
    pub cwd: PathBuf,
    pub environment: BTreeMap<OsString, OsString>,
    pub stdin: Input,
}

/// Every temporal and storage bound belongs to the caller. No defaults.
#[derive(Clone, Copy, Debug)]
pub struct Bounds {
    pub deadline: Instant,
    pub grace: Duration,
    pub settlement: Duration,
    pub poll_interval: Duration,
    pub stdout_limit: usize,
    pub stderr_limit: usize,
    pub stderr_tail: usize,
}

impl Bounds {
    /// Converts a caller-selected time budget into an absolute deadline at the process boundary.
    #[must_use]
    pub fn deadline_after(time: Duration) -> Instant {
        Instant::now() + time
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Stream {
    Stdout,
    Stderr,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Stop {
    TimedOut,
    Cancelled,
    Overflow { stream: Stream, limit: usize },
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Cleanup {
    Verified,
    Failed,
    Unknown,
}
#[derive(Debug)]
pub enum End {
    Finished(ExitStatus),
    Stopped { reason: Stop, cleanup: Cleanup },
    NotStarted { reason: String },
    SupervisionFailed { reason: String, cleanup: Cleanup },
}

/// Native wait4 values, normalised to durations and bytes; absence is never zero.
#[derive(Clone, Copy, Debug)]
pub struct Usage {
    pub user: Duration,
    pub system: Duration,
    pub peak_resident_bytes: u64,
    /// Bytes read from storage when the platform reports them.
    pub disk_read_bytes: Option<u64>,
    /// Bytes written to storage when the platform reports them.
    pub disk_written_bytes: Option<u64>,
}
#[derive(Debug)]
pub struct Report {
    pub end: End,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    pub stderr_truncated: bool,
    pub stdout_bytes: u64,
    pub stderr_bytes: u64,
    pub elapsed: Duration,
    pub usage: Option<Usage>,
}

/// Supply this boundary to logic that must remain pure in unit tests.
pub trait Runner {
    fn run(&self, request: Request, bounds: Bounds, cancelled: &dyn Fn() -> bool) -> Report;
}
