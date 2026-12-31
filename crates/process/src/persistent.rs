use crate::{
    Stop,
    native::{owned_command, pause},
};
use pipes::Pipes;
use rustix::process::Pid;
use settlement::interrupted;
use std::{
    collections::BTreeMap,
    ffi::OsString,
    io,
    ops::ControlFlow,
    path::PathBuf,
    process::{Child, ExitStatus, Stdio},
    time::{Duration, Instant},
};

mod pipes;
mod settlement;

/// Program identity and arguments admitted by the caller. The environment is explicit.
pub struct ChildCommand {
    pub program: OsString,
    pub args: Vec<OsString>,
    pub cwd: PathBuf,
    pub environment: BTreeMap<OsString, OsString>,
}

impl ChildCommand {
    /// Start a noninteractive child with caller-owned logs, or discard both streams.
    /// The caller must supervise and reap it. Set a new group for an independently
    /// stopped job, or inherit the caller's group inside an existing sandbox.
    ///
    /// # Errors
    /// Returns the file duplication or OS spawn error before handing off ownership.
    pub fn spawn_logged(self, logs: Option<(&std::fs::File, &std::fs::File)>, new_group: bool) -> io::Result<Child> {
        use std::os::unix::process::CommandExt;
        let mut child = std::process::Command::new(self.program);
        child
            .args(self.args)
            .current_dir(self.cwd)
            .env_clear()
            .envs(self.environment)
            .stdin(Stdio::null());
        if new_group {
            child.process_group(0);
        }
        if let Some((out, err)) = logs {
            child.stdout(out.try_clone()?).stderr(err.try_clone()?);
        } else {
            child.stdout(Stdio::null()).stderr(Stdio::null());
        }
        child.spawn()
    }
}

/// Lifetime limits. Each operation supplies its own absolute monotonic deadline.
#[derive(Clone, Copy, Debug)]
pub struct ChildBounds {
    pub stdout_pending_bytes: usize,
    pub stderr_tail_bytes: usize,
    pub grace: Duration,
    pub settlement: Duration,
    pub poll_interval: Duration,
}

impl ChildBounds {
    fn validate(self, deadline: Instant) -> Result<(), StartError> {
        if self.poll_interval.is_zero() || self.grace > self.settlement || deadline.checked_add(self.settlement).is_none() {
            return Err(StartError::InvalidBounds);
        }
        Ok(())
    }
}

/// Why an owned child was stopped.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ChildStop {
    Requested,
    Operation(Stop),
    Io(String),
}

/// The result of a resumable read from an owned child's stdout.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReadProgress {
    /// Bytes copied into the caller's buffer, or zero for an empty buffer.
    Bytes(usize),
    /// Stdout closed and no bytes remain to read.
    Eof,
    /// The caller cancelled or reached its deadline. The child and unread bytes remain owned.
    Interrupted(Stop),
}

/// What was observed at the end of supervision.
#[derive(Clone, Debug, Eq, PartialEq)]
#[must_use]
pub enum Settlement {
    Exited(ExitStatus),
    Stopped {
        reason: ChildStop,
        status: ExitStatus,
    },
    Unsettled {
        pid: u32,
        reason: ChildStop,
        detail: String,
        status: Option<ExitStatus>,
    },
}

/// Failure before spawn, or the settlement of a child already started.
#[derive(Debug)]
pub enum StartError {
    Cancelled,
    Deadline,
    InvalidBounds,
    Spawn(io::Error),
    Started {
        ending: Settlement,
        owner: Box<OwnedChild>,
    },
}

/// Owns the group and pipes of one interactive Unix child.
/// Callers serialize protocol operations and use the same deadline through acquire, spawn,
/// write and read. No raw pipe escapes the owner.
pub struct OwnedChild {
    child: Child,
    pid: Pid,
    pipes: Option<Pipes>,
    bounds: ChildBounds,
    ending: Option<Settlement>,
    status: Option<ExitStatus>,
    shutdown: Option<Instant>,
}

impl OwnedChild {
    /// Starts the admitted command with three nonblocking pipes.
    ///
    /// A deadline or cancellation is checked just before and after the OS spawn call.
    /// The synchronous OS spawn call itself cannot be interrupted by this API.
    pub fn spawn(
        command: ChildCommand,
        bounds: ChildBounds,
        deadline: Instant,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Self, StartError> {
        bounds.validate(deadline)?;
        let mut command = owned_command(
            command.program,
            command.args,
            command.cwd,
            command.environment,
        );
        if let Some(stop) = interrupted(deadline, cancelled) {
            return Err(if stop == Stop::Cancelled {
                StartError::Cancelled
            } else {
                StartError::Deadline
            });
        }
        let child = command
            .stdin(Stdio::piped())
            .spawn()
            .map_err(StartError::Spawn)?;
        let mut owned =
            Self { pid: Pid::from_child(&child), child, pipes: None, bounds, ending: None, status: None, shutdown: None };
        match Pipes::open(&mut owned.child, bounds) {
            Ok(pipes) => owned.pipes = Some(pipes),
            Err(error) => {
                return Err(owned.failed_start(ChildStop::Io(error.to_string())));
            }
        }
        if let Some(stop) = interrupted(deadline, cancelled) {
            return Err(owned.failed_start(ChildStop::Operation(stop)));
        }
        Ok(owned)
    }

    /// The direct child PID, for observations. This does not transfer authority to signal it.
    #[must_use]
    pub fn id(&self) -> u32 {
        self.child.id()
    }

    /// Caps subsequent protocol operations and forced cleanup by one final deadline.
    /// Repeated calls may shorten this deadline, never extend it. Cleanup observation can
    /// still use a later deadline after an unconfirmed ending has been returned.
    pub fn begin_shutdown(&mut self, deadline: Instant) {
        self.shutdown = Some(self.shutdown.map_or(deadline, |prior| prior.min(deadline)));
    }

    fn operation_deadline(&self, deadline: Instant) -> Instant {
        self.shutdown.map_or(deadline, |end| end.min(deadline))
    }

    /// The retained diagnostic bytes, including bytes collected during settlement.
    #[must_use]
    pub fn stderr_tail(&self) -> &[u8] {
        self.pipes.as_ref().map_or(&[], Pipes::stderr_tail)
    }

    /// Writes one complete byte sequence. A failed or interrupted write settles the child
    /// because the peer may already have received a prefix.
    pub fn write_until(&mut self, mut bytes: &[u8], deadline: Instant, cancelled: &dyn Fn() -> bool) -> Result<(), Settlement> {
        self.exchange(deadline, cancelled, |pipes| {
            bytes = pipes.write(bytes)?;
            Ok(bytes.is_empty().then_some(()))
        })
    }

    /// Reads available stdout into a caller-owned buffer. Zero means EOF or an empty buffer.
    pub fn read_until(
        &mut self,
        target: &mut [u8],
        deadline: Instant,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<usize, Settlement> {
        self.exchange(deadline, cancelled, |pipes| pipes.read(target))
    }

    /// Reads stdout until bytes, EOF, cancellation or the caller's deadline.
    /// An interruption leaves the child and unread bytes available for a later call.
    /// Overflow or an I/O fault settles the child and returns the observed ending.
    pub fn read_ready_until(
        &mut self,
        target: &mut [u8],
        deadline: Instant,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<ReadProgress, Settlement> {
        let empty = target.is_empty();
        match self.try_exchange(deadline, cancelled, |pipes| pipes.read(target))? {
            ControlFlow::Continue(0) if !empty => Ok(ReadProgress::Eof),
            ControlFlow::Continue(count) => Ok(ReadProgress::Bytes(count)),
            ControlFlow::Break(stop) => Ok(ReadProgress::Interrupted(stop)),
        }
    }

    /// Stops the group within its settlement allowance and any final shutdown deadline.
    pub fn stop(&mut self) -> Settlement {
        self.terminate(ChildStop::Requested)
    }

    fn exchange<T>(
        &mut self,
        deadline: Instant,
        cancelled: &dyn Fn() -> bool,
        progress: impl FnMut(&mut Pipes) -> io::Result<Option<T>>,
    ) -> Result<T, Settlement> {
        match self.try_exchange(deadline, cancelled, progress)? {
            ControlFlow::Continue(value) => Ok(value),
            ControlFlow::Break(stop) => Err(self.terminate(ChildStop::Operation(stop))),
        }
    }

    fn try_exchange<T>(
        &mut self,
        deadline: Instant,
        cancelled: &dyn Fn() -> bool,
        progress: impl FnMut(&mut Pipes) -> io::Result<Option<T>>,
    ) -> Result<ControlFlow<Stop, T>, Settlement> {
        if let Some(ending) = &self.ending {
            return Err(ending.clone());
        }
        let deadline = self.operation_deadline(deadline);
        let result = self.pipes.as_mut().map_or_else(
            || Err(ChildStop::Io("child pipes were not admitted".to_owned())),
            |pipes| pipes.exchange(deadline, cancelled, progress),
        );
        match result {
            Ok(value) => Ok(ControlFlow::Continue(value)),
            Err(ChildStop::Operation(stop @ (Stop::Cancelled | Stop::TimedOut))) => Ok(ControlFlow::Break(stop)),
            Err(reason) => Err(self.terminate(reason)),
        }
    }
}
