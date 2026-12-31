//! One language server for one question: how it is found, started, asked and ended.
//!
//! The server is `tsrs`, found on `PATH` and nowhere else, so Code Belt never runs a program that
//! the examined workspace supplies. Every request has a bound, and a waiting request asks the
//! caller "must I stop?" several times a second. A server that cannot answer in time, or that
//! cannot take a request in time, is closed and settled before the request returns: no server
//! outlives the session that started it.
//!
//! The server runs in the workspace, and there a relative name means another file than in the
//! folder that Code Belt was started in. A relative folder of `PATH` would let the workspace supply
//! `tsrs`, or the `node` that the tsrs script asks the system for. A relative `TSRS_BINARY`
//! would name a program of the workspace. So Code Belt joins each of these names to its own folder
//! and gives the server the absolute ones. A link stays a link: the one program of a tool
//! manager chooses what to do by the name that it was started with. Other variables that hold a
//! relative path are passed on as they are.
//!
//! Start the native tsrs binary to avoid Node launcher overhead. Fall back to the script
//! unless exactly one platform binary is found.

use std::time::Duration;

use ait_process::Settlement as ChildSettlement;

mod budget;
mod launch;
mod lifetime;
mod owned_transport;
mod protocol;
mod tsserver;
pub(crate) use tsserver::TsServer;
pub(crate) mod service;

pub(crate) use budget::{Budget, SETTLEMENT};
pub(crate) use launch::{behind_the_shim, installed, look, native_beside, version_token};
pub(crate) use owned_transport::PendingSession;
use owned_transport::{SessionEnd as TransportEnd, SessionTransport};
pub(crate) use protocol::file_uri_path;

pub(crate) const REQUEST_BOUND: Duration = Duration::from_secs(20);
const SCHEMA_CONTENT_LIMIT: u64 = 16 * 1024 * 1024;

/// The observed end of one or more provider processes.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Settlement {
    Reaped,
    Unsettled(String),
}

impl Settlement {
    pub(crate) fn all(settlements: Vec<Self>) -> Self {
        let reasons: Vec<String> = settlements
            .into_iter()
            .filter_map(|settlement| match settlement {
                Self::Reaped => None,
                Self::Unsettled(reason) => Some(reason),
            })
            .collect();
        if reasons.is_empty() {
            Self::Reaped
        } else {
            Self::Unsettled(reasons.join("; "))
        }
    }
}

/// How long a language server lives.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum SessionPolicy {
    /// As long as the `Code` value that started it: one command, or a whole `code-belt serve`.
    #[default]
    Call,
    /// As long as callers use it: the keeper of this machine holds it, under a cap.
    Kept,
    /// The kept server where a keeper can run, and otherwise one of this call.
    Preferred,
}

pub(crate) struct Session {
    /// The server and its pipes, retained until settlement is verified.
    transport: Option<Box<SessionTransport>>,
    pending: Option<PendingSession>,
    ended: Option<ChildSettlement>,
    /// Why the session was closed, if it can no longer receive messages.
    closed: Option<String>,
    next_id: i32,
    /// How long one request may take, from its start to its answer.
    bound: Duration,
    /// The only folder from which a language server may ask Code Belt for schema content.
    workspace: std::path::PathBuf,
    /// Bytes of local schema content that this session may supply.
    schema_content_remaining: u64,
    /// The documents that the last question opened, which the server still holds. The next question
    /// takes back those that it opens too, and the others are closed before it asks anything.
    leaving: Vec<lsp_types::Uri>,
    /// The first request spends the deadline already used to start this child.
    startup: Option<Budget>,
}

/// Why a session did not start.
#[derive(Debug)]
pub(crate) enum NotStarted {
    /// `tsrs` is not on `PATH`.
    Missing,
    /// `tsrs` is on `PATH` and did not start.
    Failed(String),
}

/// Startup failed before a child existed, or started a child that still needs observation.
#[derive(Debug)]
pub(crate) enum SessionStartFailure {
    BeforeStart(NotStarted),
    Started {
        detail: String,
        owner: PendingSession,
    },
}

impl From<NotStarted> for SessionStartFailure {
    fn from(failure: NotStarted) -> Self {
        Self::BeforeStart(failure)
    }
}

/// The result of ending a session while preserving any child that is not yet verified gone.
#[derive(Debug)]
pub(crate) enum SessionEnd {
    Settled,
    Pending(PendingSession),
}

/// Why a request has no answer.
#[derive(Debug, Eq, PartialEq)]
pub(crate) enum NoAnswer {
    /// The caller asked the question to stop.
    Stopped,
    /// The request failed: its kind says whether asking again can succeed, and the message says why.
    Failed(FailureKind, String),
}

/// Whether a failed request can succeed when it is asked again. It is decided by the code of an
/// error or by the bound of the session, never by the text of a message: a server may reword it.
#[derive(Debug, Eq, PartialEq, Clone, Copy)]
pub(crate) enum FailureKind {
    /// The server changed its analysis under the request (LSP `ContentModified`, -32801). The same
    /// request may succeed when it is replayed once.
    ContentModified,
    /// The request ended before the server gave a stable answer: its bound passed, or the server
    /// cancelled it (LSP `RequestCancelled` -32800, `ServerCancelled` -32802). A later question
    /// may succeed.
    Unsettled,
    /// The server answered that it will not do what the request asks: LSP `RequestFailed`
    /// (-32803), or the code 0 that gopls gives such an answer. The message is its reason.
    Declined,
    /// Any other failure: a refused request, a malformed answer, or a server that is gone.
    Permanent,
}

impl Session {
    /// Ends the server within `settle`. The session is closed by this.
    pub(crate) fn end(mut self, settle: Budget) -> SessionEnd {
        if let Some(mut pending) = self.pending.take() {
            return match pending.observe_until(settle.deadline(), &|| false) {
                Ok(Some(_)) => SessionEnd::Settled,
                Ok(None) | Err(_) => SessionEnd::Pending(pending),
            };
        }
        if let Some(transport) = self.transport.take() {
            return match transport.end(settle) {
                TransportEnd::Settled(_) => SessionEnd::Settled,
                TransportEnd::Unsettled { ending, owner } => SessionEnd::Pending(PendingSession::new(ending, owner)),
            };
        }
        SessionEnd::Settled
    }

    /// Whether the server of the session still runs.
    pub(crate) fn running(&mut self) -> bool {
        if let Some(pending) = &mut self.pending {
            pending.running()
        } else {
            self.transport
                .as_mut()
                .is_some_and(|transport| transport.running())
        }
    }

    pub(crate) fn failed_start(self, failure: NotStarted) -> SessionStartFailure {
        let detail = match &failure {
            NotStarted::Missing => "the provider was not found".to_owned(),
            NotStarted::Failed(reason) => reason.clone(),
        };
        match self.end(Budget::after(SETTLEMENT)) {
            SessionEnd::Settled => SessionStartFailure::BeforeStart(failure),
            SessionEnd::Pending(owner) => SessionStartFailure::Started { detail, owner },
        }
    }

    fn settle_for_close(&mut self, settle: Budget) -> Settlement {
        if let Some(pending) = &self.pending {
            return Settlement::Unsettled(pending.reason());
        }
        let Some(transport) = self.transport.take() else {
            return self.ended.take().map_or_else(
                || Settlement::Unsettled("the session has no process owner".to_owned()),
                settlement,
            );
        };
        match transport.end(settle) {
            TransportEnd::Settled(ending) => {
                let result = settlement(ending.clone());
                self.ended = Some(ending);
                result
            }
            TransportEnd::Unsettled { ending, owner } => {
                let pending = PendingSession::new(ending.clone(), owner);
                let reason = pending.reason();
                self.ended = Some(ending);
                self.pending = Some(pending);
                Settlement::Unsettled(reason)
            }
        }
    }
}

fn settlement(ending: ChildSettlement) -> Settlement {
    match ending {
        ChildSettlement::Exited(_) | ChildSettlement::Stopped { .. } => Settlement::Reaped,
        ChildSettlement::Unsettled { pid, reason, detail, .. } => Settlement::Unsettled(format!(
            "provider child {pid} cleanup is pending ({reason:?}): {detail}"
        )),
    }
}

#[cfg(test)]
#[path = "../tests/process/internal/session.rs"]
mod process;

#[cfg(test)]
#[path = "../tests/process/internal/session_schema_content.rs"]
mod schema_content_process;
