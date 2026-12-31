use super::{ChildCommand, ChildStop, OwnedChild, Pipes, Settlement, StartError, pause};
use crate::{Stop, native::signal};
use rustix::{
    io::Errno,
    process::{Signal, test_kill_process_group},
};
use std::{fmt, io, process::ExitStatus, time::Instant};

impl OwnedChild {
    /// Closes stdin and observes the natural ending within the caller's deadline.
    /// Read the protocol's final response first. Pending stdout is discarded here.
    pub fn finish(&mut self, deadline: Instant, cancelled: &dyn Fn() -> bool) -> Settlement {
        if let Some(ending) = &self.ending {
            return ending.clone();
        }
        self.close_input();
        let deadline = self.operation_deadline(deadline);
        match self.wait_for_exit(deadline, cancelled) {
            Ok(status) => {
                let ending = self.natural_end(status);
                self.record(ending)
            }
            Err(reason) => self.terminate(reason),
        }
    }

    /// Rechecks cleanup after this owner has recorded an ending, without signalling the group.
    ///
    /// Verified endings return their witnessed status. An unsettled ending continues the
    /// existing bounded reap, pipe-closure and group-absence observation. The original ending
    /// and its reason remain unchanged.
    /// Returns `None` if cleanup is still pending when the deadline is reached.
    ///
    /// # Errors
    ///
    /// Returns `InvalidInput` if no ending has been recorded. Other I/O errors mean observation
    /// failed.
    pub fn observe_cleanup_until(&mut self, deadline: Instant) -> io::Result<Option<ExitStatus>> {
        match self.ending.as_ref() {
            Some(Settlement::Exited(status) | Settlement::Stopped { status, .. }) => Ok(Some(*status)),
            Some(Settlement::Unsettled { .. }) => self.observe_stop(deadline),
            None => Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "cleanup observation requires a recorded ending",
            )),
        }
    }

    fn wait_for_exit(&mut self, deadline: Instant, cancelled: &dyn Fn() -> bool) -> Result<ExitStatus, ChildStop> {
        loop {
            if let Some(reason) = interrupted(deadline, cancelled) {
                return Err(ChildStop::Operation(reason));
            }
            if let Some(status) = self
                .try_finish()
                .map_err(|error| ChildStop::Io(error.to_string()))?
            {
                return Ok(status);
            }
            pause(self.bounds.poll_interval, deadline);
        }
    }

    fn natural_end(&self, status: ExitStatus) -> Settlement {
        match self.group_absent() {
            Ok(true) => Settlement::Exited(status),
            Ok(false) => self.unsettled(
                ChildStop::Requested,
                "a process group still exists after leader exit",
            ),
            Err(error) => self.unsettled(ChildStop::Requested, error.to_string()),
        }
    }

    fn try_finish(&mut self) -> io::Result<Option<ExitStatus>> {
        self.drain()?;
        // Keep the leader waitable while any descendant still holds its output pipes.
        if self.pipes_closed() {
            self.reap()?;
        }
        Ok(self.status)
    }

    /// Stops this group without waiting past the caller's deadline or this child's
    /// configured settlement window. Even with no time left, it sends the stop signals
    /// and checks cleanup once. If cleanup is unverified, keep this owner and use
    /// [`Self::observe_cleanup_until`] to check it later.
    pub fn stop_until(&mut self, deadline: Instant) -> Settlement {
        self.terminate_within(ChildStop::Requested, Some(deadline))
    }

    pub(super) fn terminate(&mut self, reason: ChildStop) -> Settlement {
        self.terminate_within(reason, None)
    }

    fn terminate_within(&mut self, reason: ChildStop, deadline: Option<Instant>) -> Settlement {
        if let Some(ending) = &self.ending {
            return ending.clone();
        }
        self.close_input();
        let start = Instant::now();
        let limit = start.checked_add(self.bounds.settlement).unwrap_or(start);
        let deadline = self.operation_deadline(deadline.map_or(limit, |deadline| deadline.min(limit)));
        let grace = (start + self.bounds.grace).min(deadline);
        let signal_error = signal(self.pid, Signal::TERM).err();
        let drain_error = self.drain_until(grace);
        // Signal before reaping, while the PID still identifies our unreaped leader.
        let kill_error = signal(self.pid, Signal::KILL).err();
        let outcome = self.observe_stop(deadline);
        let ending = match outcome {
            Ok(Some(status)) => Settlement::Stopped { reason, status },
            Ok(None) => {
                let detail = signal_error.or(kill_error).or(drain_error).map_or_else(
                    || "leader reap, pipe closure or group absence was not observed in time".to_owned(),
                    |error| error.to_string(),
                );
                self.unsettled(reason, detail)
            }
            Err(error) => self.unsettled(reason, error.to_string()),
        };
        self.record(ending)
    }

    fn observe_stop(&mut self, deadline: Instant) -> io::Result<Option<ExitStatus>> {
        let mut drain_error = None;
        loop {
            drain_error = self.drain().err().or(drain_error);
            self.reap()?;
            if let Some(status) = self.status
                && self.pipes_closed()
                && self.group_absent()?
            {
                return Ok(Some(status));
            }
            if Instant::now() >= deadline {
                return drain_error.map_or(Ok(None), Err);
            }
            pause(self.bounds.poll_interval, deadline);
        }
    }

    fn drain_until(&mut self, deadline: Instant) -> Option<io::Error> {
        let mut error = None;
        while Instant::now() < deadline {
            error = self.drain().err().or(error);
            pause(self.bounds.poll_interval, deadline);
        }
        error
    }

    fn reap(&mut self) -> io::Result<()> {
        if self.status.is_none() {
            self.status = self.child.try_wait()?;
        }
        Ok(())
    }

    fn group_absent(&self) -> io::Result<bool> {
        match test_kill_process_group(self.pid) {
            Err(Errno::SRCH) => Ok(true),
            // Permission to signal can differ from permission to observe an occupied group.
            Ok(()) | Err(Errno::PERM) => Ok(false),
            Err(error) => Err(error.into()),
        }
    }

    fn drain(&mut self) -> io::Result<()> {
        self.pipes.as_mut().map_or(Ok(()), Pipes::drain)
    }

    fn close_input(&mut self) {
        if let Some(pipes) = &mut self.pipes {
            pipes.close_input();
        }
    }

    fn pipes_closed(&self) -> bool {
        self.pipes.as_ref().is_none_or(Pipes::closed)
    }

    fn unsettled(&self, reason: ChildStop, detail: impl Into<String>) -> Settlement {
        Settlement::Unsettled { pid: self.id(), reason, detail: detail.into(), status: self.status }
    }

    pub(super) fn failed_start(mut self, reason: ChildStop) -> StartError {
        let ending = self.terminate(reason);
        StartError::Started { ending, owner: Box::new(self) }
    }

    fn record(&mut self, ending: Settlement) -> Settlement {
        self.ending = Some(ending.clone());
        ending
    }
}

impl Drop for OwnedChild {
    fn drop(&mut self) {
        if self.ending.is_none() {
            drop(self.stop());
        } else {
            // A previously reported unsettled child may have exited since the last observation.
            let _ = self.reap();
        }
    }
}
impl fmt::Debug for OwnedChild {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("OwnedChild")
            .field("pid", &self.id())
            .field("ending", &self.ending)
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for ChildCommand {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ChildCommand")
            .finish_non_exhaustive()
    }
}

pub(super) fn interrupted(deadline: Instant, cancelled: &dyn Fn() -> bool) -> Option<Stop> {
    if cancelled() {
        Some(Stop::Cancelled)
    } else {
        (Instant::now() >= deadline).then_some(Stop::TimedOut)
    }
}
