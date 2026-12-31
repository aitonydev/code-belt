use std::process::ExitStatus;
use std::time::{Duration, Instant};

use ait_process::Settlement as ChildSettlement;

use super::transport::SessionTransport;
use crate::session::{Budget, FailureKind, NoAnswer};

#[derive(Debug)]
pub(crate) struct PendingSession {
    ending: ChildSettlement,
    owner: Box<SessionTransport>,
}

impl PendingSession {
    pub(in crate::session) const fn new(ending: ChildSettlement, owner: Box<SessionTransport>) -> Self {
        Self { ending, owner }
    }

    pub(crate) fn reason(&self) -> String {
        match &self.ending {
            ChildSettlement::Unsettled { pid, reason, detail, .. } => {
                format!("provider child {pid} cleanup is pending ({reason:?}): {detail}")
            }
            ChildSettlement::Exited(_) | ChildSettlement::Stopped { .. } => {
                "provider child cleanup was already verified".to_owned()
            }
        }
    }

    pub(crate) fn observe_until(
        &mut self,
        deadline: Instant,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Option<ExitStatus>, NoAnswer> {
        let budget = Budget::until(deadline);
        loop {
            if cancelled() {
                return Err(NoAnswer::Stopped);
            }
            let next = Budget::after(budget.left().min(Duration::from_millis(20)))
                .deadline()
                .min(deadline);
            let observed = self
                .owner
                .observe_cleanup_until(next)
                .map_err(|error| NoAnswer::Failed(FailureKind::Permanent, error.to_string()))?;
            if observed.is_some() || budget.left().is_zero() {
                return Ok(observed);
            }
        }
    }

    pub(crate) fn running(&mut self) -> bool {
        self.owner.running()
    }
}
