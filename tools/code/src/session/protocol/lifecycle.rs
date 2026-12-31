//! Ending a session: the orderly shutdown of the server, and the close that settles it when the
//! exchange has failed.

use lsp_types::notification::Exit;
use lsp_types::request::Shutdown;

use crate::session::{Budget, FailureKind, NoAnswer, Session, SessionEnd, Settlement, TransportEnd};

impl Session {
    /// Sends the LSP shutdown request and exit notification before ending the child.
    /// Protocol work and forced cleanup share the caller's final deadline.
    pub(crate) fn shutdown(mut self, settle: Budget) -> SessionEnd {
        if self.closed.is_some() {
            return self.end(settle);
        }
        let Some(transport) = self.transport.as_mut() else {
            return self.end(settle);
        };
        transport.begin_shutdown(settle);
        self.bound = settle.left() / 2;
        if self.request::<Shutdown>((), &|| false).is_ok()
            && self.notify::<Exit>(()).is_ok()
            && let Some(transport) = self.transport.take()
        {
            return match transport.finish(settle) {
                TransportEnd::Settled(_) => SessionEnd::Settled,
                TransportEnd::Unsettled { ending, owner } => {
                    SessionEnd::Pending(crate::session::PendingSession::new(ending, owner))
                }
            };
        }
        self.end(settle)
    }

    /// Leaves a document open until the next request, which closes it first.
    pub(crate) fn leave(&mut self, uri: lsp_types::Uri) {
        self.leaving.push(uri);
    }

    /// Takes back a document that the last question left open. False when the server closed it.
    pub(crate) fn take_back(&mut self, uri: &lsp_types::Uri) -> bool {
        let at = self.leaving.iter().position(|left| left == uri);
        at.map(|at| self.leaving.swap_remove(at)).is_some()
    }

    pub(crate) const fn is_closed(&self) -> bool {
        self.closed.is_some()
    }

    /// Closes the session. The server is killed and its end is awaited within the settlement
    /// allowance; the reason returned names what the settlement observed. A closed session
    /// writes and asks nothing more.
    pub(super) fn close(&mut self, outcome: NoAnswer) -> NoAnswer {
        let diagnostic = self
            .transport
            .as_ref()
            .map(|transport| transport.diagnostic());
        let (kind, reason) = match &outcome {
            NoAnswer::Stopped => (FailureKind::Permanent, "the outgoing write was cancelled"),
            NoAnswer::Failed(kind, reason) => (*kind, reason.as_str()),
        };
        let settlement = self.settle_for_close(Budget::after(crate::session::SETTLEMENT));
        let settled = match &settlement {
            Settlement::Reaped => "the server was reaped".to_owned(),
            Settlement::Unsettled(why) => format!("the server was not reaped: {why}"),
        };
        let diagnostic = diagnostic
            .filter(|detail| !detail.is_empty())
            .map_or_else(String::new, |detail| format!("; stderr: {detail}"));
        let closing = format!("{reason}; {settled}{diagnostic}");
        self.closed = Some(closing.clone());
        match (outcome, settlement) {
            (NoAnswer::Stopped, Settlement::Reaped) => NoAnswer::Stopped,
            _ => NoAnswer::Failed(kind, closing),
        }
    }
}
