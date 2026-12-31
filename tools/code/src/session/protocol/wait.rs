//! Reading until a notification or a deadline: the wait for a validation result, and the reason
//! that a read or a write ended without its answer.

use std::cell::Cell;
use std::time::Instant;

use ait_process::{ChildStop, Settlement as ChildSettlement, Stop};
use lsp_server::Notification;
use lsp_types::notification::{Notification as Tells, PublishDiagnostics};
use lsp_types::{Diagnostic, PublishDiagnosticsParams, Uri};

use crate::session::owned_transport::SessionReadFailure;
use crate::session::{Budget, FailureKind, NoAnswer, Session};

/// Why a read or a write did not finish. The caller acts on the kind, not on the text.
#[derive(Debug, Eq, PartialEq)]
pub(super) enum Wait {
    Stopped,
    Bound,
    Gone(String),
}

/// The reason a read or a write ended. The caller's stop and the bound are not failures of the
/// server; a child that ended names its own stop reason.
pub(super) fn wait_failure(failure: SessionReadFailure, stop: &dyn Fn() -> bool) -> Wait {
    match failure {
        SessionReadFailure::Interrupted(Stop::Cancelled) if stop() => Wait::Stopped,
        SessionReadFailure::Interrupted(interruption) => interrupted(interruption),
        SessionReadFailure::Ended(ending) => ended(&ending),
        SessionReadFailure::Eof => Wait::Gone("the server closed its output".to_owned()),
        SessionReadFailure::Truncated => Wait::Gone("the server closed a partial frame".to_owned()),
        SessionReadFailure::Malformed(reason) => Wait::Gone(reason),
        SessionReadFailure::Decode { detail, ending } => Wait::Gone(format!(
            "the server sent a malformed frame: {detail}; {ending:?}"
        )),
        SessionReadFailure::BufferLimit { limit, ending } => Wait::Gone(format!(
            "the server exceeded the {limit} byte frame limit; {ending:?}"
        )),
    }
}

/// An interruption of the read itself: a cancel, a deadline, or a stream over its bound.
fn interrupted(interruption: Stop) -> Wait {
    match interruption {
        Stop::Cancelled => Wait::Gone("the provider read was cancelled".to_owned()),
        Stop::TimedOut => Wait::Bound,
        Stop::Overflow { stream, limit } => Wait::Gone(format!(
            "the provider {stream:?} exceeded its {limit} byte bound"
        )),
    }
}

/// The end of the child. Its stop reason decides whether the wait was the bound, the caller's
/// cancel, or a server that is gone.
fn ended(ending: &ChildSettlement) -> Wait {
    match ending {
        ChildSettlement::Stopped { reason, .. } | ChildSettlement::Unsettled { reason, .. } => match reason {
            ChildStop::Operation(Stop::TimedOut) => Wait::Bound,
            ChildStop::Operation(Stop::Cancelled) => Wait::Stopped,
            _ => Wait::Gone(format!("the provider ended: {ending:?}")),
        },
        ChildSettlement::Exited(_) => Wait::Gone(format!("the provider ended: {ending:?}")),
    }
}

impl Session {
    /// Reads the messages of the server until `ready` says that one of its notifications ends
    /// the wait, until `deadline`, or until the caller says stop. A request of the server is
    /// answered meanwhile. `Ok(false)`: the deadline came first, and the session stays open.
    pub(crate) fn wait_until(
        &mut self,
        deadline: Instant,
        stop: &dyn Fn() -> bool,
        ready: &dyn Fn(&Notification) -> bool,
    ) -> Result<bool, NoAnswer> {
        let budget = Budget::until(deadline);
        loop {
            match self.receive(budget, stop) {
                Ok(lsp_server::Message::Notification(told)) if ready(&told) => return Ok(true),
                Ok(lsp_server::Message::Request(asked)) => {
                    self.answer_the_server(asked, budget, stop)?;
                }
                Ok(_) => {}
                Err(Wait::Bound) => return Ok(false),
                Err(Wait::Stopped) => return Err(NoAnswer::Stopped),
                Err(Wait::Gone(reason)) => {
                    return Err(self.close(NoAnswer::Failed(FailureKind::Permanent, reason)));
                }
            }
        }
    }

    /// Waits for a validation notification from one open document. A timeout is a failure, not
    /// an empty validation result.
    pub(crate) fn diagnostics(&mut self, uri: &Uri, stop: &dyn Fn() -> bool) -> Result<Vec<Diagnostic>, NoAnswer> {
        let diagnostics = Cell::new(None);
        let ready = self.wait_until(
            Budget::after(self.bound).deadline(),
            stop,
            &|notification| {
                if notification.method != PublishDiagnostics::METHOD {
                    return false;
                }
                let Ok(params) = serde_json::from_value::<PublishDiagnosticsParams>(notification.params.clone()) else {
                    return false;
                };
                if params.uri != *uri {
                    return false;
                }
                diagnostics.set(Some(params.diagnostics));
                true
            },
        )?;
        if !ready {
            return Err(NoAnswer::Failed(
                FailureKind::Permanent,
                format!("{} did not publish validation diagnostics", uri.as_str()),
            ));
        }
        diagnostics.take().ok_or_else(|| {
            NoAnswer::Failed(
                FailureKind::Permanent,
                "the diagnostics response was not retained".to_owned(),
            )
        })
    }
}
