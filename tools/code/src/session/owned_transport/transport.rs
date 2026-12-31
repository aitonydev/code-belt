use std::io;
use std::process::ExitStatus;
use std::time::Instant;

use ait_process::{ChildBounds, ChildCommand, OwnedChild, Settlement as ChildSettlement, StartError as ChildStartError};
use rustix::process::{Pid, WaitId, WaitIdOptions, waitid};

use super::outcome::{SessionEnd, SessionStartFailure};
use crate::session::Budget;

#[derive(Debug)]
pub(in crate::session) struct SessionTransport {
    pub(super) child: OwnedChild,
    pub(super) received: Vec<u8>,
    pub(super) frame_limit: usize,
    /// Bytes of an oversized frame still to pass over before the next frame starts.
    pub(super) skip: usize,
    pub(super) discarded: Discarded,
}

/// The oversized frames passed over unread. A reply among them is lost, so a request that ends
/// without its answer names them.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(in crate::session) struct Discarded {
    pub(in crate::session) frames: usize,
    pub(in crate::session) bytes: usize,
}

impl Discarded {
    /// What was passed over after `before`, as a clause for a request that ended without its
    /// answer: the answer may have been one of these frames.
    pub(in crate::session) fn since(self, before: Self) -> String {
        let frames = self.frames.saturating_sub(before.frames);
        if frames == 0 {
            return String::new();
        }
        format!(
            "; {frames} frame(s) of {} bytes over the frame limit were passed over unread, and the answer may have been one of them",
            self.bytes.saturating_sub(before.bytes)
        )
    }
}

pub(super) const READ_CHUNK: usize = 8192;

impl SessionTransport {
    pub(in crate::session) const fn from_child(child: OwnedChild, frame_limit: usize) -> Self {
        Self { child, received: Vec::new(), frame_limit, skip: 0, discarded: Discarded { frames: 0, bytes: 0 } }
    }

    pub(in crate::session) fn spawn(
        command: ChildCommand,
        bounds: ChildBounds,
        deadline: Instant,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Self, SessionStartFailure> {
        let frame_limit = bounds.stdout_pending_bytes;
        // One coalesced pipe read can contain a capped frame and later frames.
        let mut child_bounds = bounds;
        child_bounds.stdout_pending_bytes = frame_limit.saturating_add(READ_CHUNK);
        let child = match OwnedChild::spawn(command, child_bounds, deadline, cancelled) {
            Ok(child) => child,
            Err(ChildStartError::Started { ending, owner }) => {
                return Err(SessionStartFailure::Started {
                    detail: "the child started but its startup did not complete".to_owned(),
                    ending,
                    owner: Box::new(Self::from_child(*owner, frame_limit)),
                });
            }
            Err(error) => return Err(SessionStartFailure::Process(error)),
        };
        Ok(Self::from_child(child, frame_limit))
    }

    pub(in crate::session) const fn discarded(&self) -> Discarded {
        self.discarded
    }

    #[cfg(test)]
    pub(in crate::session) fn id(&self) -> u32 {
        self.child.id()
    }

    pub(in crate::session) fn running(&mut self) -> bool {
        let Ok(raw) = i32::try_from(self.child.id()) else {
            return false;
        };
        let Some(pid) = Pid::from_raw(raw) else {
            return false;
        };
        waitid(
            WaitId::Pid(pid),
            WaitIdOptions::EXITED | WaitIdOptions::NOHANG | WaitIdOptions::NOWAIT,
        )
        .is_ok_and(|event| event.is_none())
    }

    pub(in crate::session) fn diagnostic(&self) -> String {
        ait_core::redact::redact(&String::from_utf8_lossy(self.child.stderr_tail()))
            .text()
            .trim()
            .to_owned()
    }

    #[cfg(test)]
    pub(super) fn failed_initialization(self, detail: String) -> SessionStartFailure {
        let mut owner = Box::new(self);
        let ending = owner.child.stop();
        SessionStartFailure::Started { detail, ending, owner }
    }

    pub(super) fn observe_cleanup_until(&mut self, deadline: Instant) -> io::Result<Option<ExitStatus>> {
        self.child.observe_cleanup_until(deadline)
    }

    pub(in crate::session) fn begin_shutdown(&mut self, budget: Budget) {
        self.child.begin_shutdown(budget.deadline());
    }

    pub(in crate::session) fn finish(self, budget: Budget) -> SessionEnd {
        let mut owner = Box::new(self);
        let wait = Budget::after(budget.left() / 2);
        let ending = owner.child.finish(wait.deadline(), &|| false);
        Self::observed(owner, ending)
    }

    pub(in crate::session) fn end(self, budget: Budget) -> SessionEnd {
        let mut owner = Box::new(self);
        let ending = owner.child.stop_until(budget.deadline());
        Self::observed(owner, ending)
    }

    fn observed(owner: Box<Self>, ending: ChildSettlement) -> SessionEnd {
        match ending {
            ChildSettlement::Unsettled { .. } => SessionEnd::Unsettled { ending, owner },
            ChildSettlement::Exited(_) | ChildSettlement::Stopped { .. } => SessionEnd::Settled(ending),
        }
    }
}
