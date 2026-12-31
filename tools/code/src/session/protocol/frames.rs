//! One frame in each direction. A write or a read that fails closes the session, because the
//! server may hold the rest of a partial frame.

use lsp_server::{Message, Notification};
use lsp_types::notification::{DidCloseTextDocument, Notification as Tells};
use lsp_types::{DidCloseTextDocumentParams, TextDocumentIdentifier, Uri};

use super::wait::{Wait, wait_failure};
use crate::session::owned_transport::SessionReadFailure;
use crate::session::{Budget, FailureKind, NoAnswer, Session, SessionTransport};

/// The notification that a document is closed.
fn closed(uri: Uri) -> Result<Message, NoAnswer> {
    let params = DidCloseTextDocumentParams { text_document: TextDocumentIdentifier { uri } };
    let params = serde_json::to_value(params).map_err(|error| NoAnswer::Failed(FailureKind::Permanent, error.to_string()))?;
    let method = DidCloseTextDocument::METHOD.to_owned();
    Ok(Message::Notification(Notification::new(method, params)))
}

/// Why a frame was not written whole.
fn not_written(wait: Wait) -> NoAnswer {
    let reason = match wait {
        Wait::Stopped => return NoAnswer::Stopped,
        Wait::Bound => "the outgoing write did not finish within the bound".to_owned(),
        Wait::Gone(reason) => reason,
    };
    NoAnswer::Failed(FailureKind::Permanent, reason)
}

impl Session {
    /// Writes one frame within `budget`. A partial write closes the session. A request is written
    /// after the end of each document that the question before it opened and this one did not.
    pub(super) fn send(&mut self, message: &Message, budget: Budget, stop: &dyn Fn() -> bool) -> Result<(), NoAnswer> {
        if matches!(message, Message::Request(_)) {
            while let Some(uri) = self.leaving.pop() {
                self.write(&closed(uri)?, budget, stop)?;
            }
        }
        self.write(message, budget, stop)
    }

    fn write(&mut self, message: &Message, budget: Budget, stop: &dyn Fn() -> bool) -> Result<(), NoAnswer> {
        let transport = self
            .transport_mut()
            .map_err(|reason| NoAnswer::Failed(FailureKind::Permanent, reason))?;
        match transport.write_message(message, budget.deadline(), stop) {
            Ok(()) if budget.left().is_zero() => Err(self.close(not_written(Wait::Bound))),
            Ok(()) => Ok(()),
            Err(SessionReadFailure::Malformed(reason)) => Err(NoAnswer::Failed(FailureKind::Permanent, reason)),
            Err(failure) => Err(self.close(not_written(wait_failure(failure, stop)))),
        }
    }

    fn transport_mut(&mut self) -> Result<&mut SessionTransport, String> {
        if let Some(reason) = &self.closed {
            return Err(format!("the session is closed: {reason}"));
        }
        self.transport
            .as_deref_mut()
            .ok_or_else(|| "the session has no active transport".to_owned())
    }

    pub(super) fn receive(&mut self, budget: Budget, stop: &dyn Fn() -> bool) -> Result<Message, Wait> {
        let transport = self.transport_mut().map_err(Wait::Gone)?;
        let message = transport
            .read_message(budget.deadline(), stop)
            .map_err(|failure| wait_failure(failure, stop))?;
        if budget.left().is_zero() {
            Err(Wait::Bound)
        } else {
            Ok(message)
        }
    }
}
