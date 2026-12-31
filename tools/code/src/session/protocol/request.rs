//! Asking one request: the request is written, and the answer is read while the server's own
//! requests are answered and its notifications are passed over.

use lsp_server::{Message, Request, RequestId};
use lsp_types::notification::Cancel;
use lsp_types::request::Request as Asks;
use lsp_types::{CancelParams, NumberOrString};

use super::wait::Wait;
use crate::session::owned_transport::Discarded;
use crate::session::{Budget, FailureKind, NoAnswer, Session, SessionTransport};

/// The LSP codes that the specification gives a request which the server ended before it
/// answered.
pub(super) const REQUEST_CANCELLED: i32 = -32800;
pub(super) const CONTENT_MODIFIED: i32 = -32801;
pub(super) const SERVER_CANCELLED: i32 = -32802;
pub(super) const REQUEST_FAILED: i32 = -32803;
/// gopls gives no code to the error of a request that it will not do.
pub(super) const UNCODED: i32 = 0;

/// The kind of a response error, read from its code. A code that the specification does not
/// name for a cancelled or invalidated request is permanent: its message is never read.
const fn response_kind(code: i32) -> FailureKind {
    match code {
        CONTENT_MODIFIED => FailureKind::ContentModified,
        REQUEST_CANCELLED | SERVER_CANCELLED => FailureKind::Unsettled,
        REQUEST_FAILED | UNCODED => FailureKind::Declined,
        _ => FailureKind::Permanent,
    }
}

impl Session {
    /// The oversized frames this session's transport has passed over.
    pub(super) fn discarded(&self) -> Discarded {
        self.transport
            .as_deref()
            .map_or_else(Discarded::default, SessionTransport::discarded)
    }

    /// Asks one request and waits for its answer, for at most the bound.
    pub(crate) fn request<R: Asks>(&mut self, params: R::Params, stop: &dyn Fn() -> bool) -> Result<R::Result, NoAnswer> {
        let failed = |kind: FailureKind, reason: String| NoAnswer::Failed(kind, format!("{}: {reason}", R::METHOD));
        if stop() {
            return Err(NoAnswer::Stopped);
        }
        let budget = Budget::after(self.bound);
        let number = self.next_id;
        let id = RequestId::from(number);
        self.next_id += 1;
        let params = serde_json::to_value(params).map_err(|error| failed(FailureKind::Permanent, error.to_string()))?;
        let message = Message::Request(Request::new(id.clone(), R::METHOD.to_owned(), params));
        let budget = self
            .startup
            .take()
            .map_or(budget, |startup| startup.earlier(budget));
        let before = self.discarded();
        self.send(&message, budget, stop)
            .map_err(|ending| match ending {
                NoAnswer::Stopped => ending,
                NoAnswer::Failed(kind, reason) => failed(kind, reason),
            })?;
        loop {
            let message = self.next_while_asking((number, before), budget, stop, &failed)?;
            if let Some(result) = self.answer_to::<R>(message, &id, &failed, budget, stop)? {
                return Ok(result);
            }
        }
    }

    /// The next message while request `number` waits. When the caller says stop, the server is
    /// told to drop the request, and its late answer, if one comes, is passed over by the next
    /// request: so a kept session stays fit to ask. A cancel that cannot be written closes the
    /// session, and the stop still ends the request.
    fn next_while_asking(
        &mut self,
        (number, before): (i32, Discarded),
        budget: Budget,
        stop: &dyn Fn() -> bool,
        failed: &dyn Fn(FailureKind, String) -> NoAnswer,
    ) -> Result<Message, NoAnswer> {
        match self.receive(budget, stop) {
            Ok(message) => Ok(message),
            Err(Wait::Stopped) => {
                let _ = self.notify_within::<Cancel>(
                    CancelParams { id: NumberOrString::Number(number) },
                    budget,
                    &|| false,
                );
                Err(NoAnswer::Stopped)
            }
            Err(Wait::Bound) => {
                let reason = format!(
                    "no answer within {} ms{}",
                    self.bound.as_millis(),
                    self.discarded().since(before)
                );
                Err(self.close(failed(FailureKind::Unsettled, reason)))
            }
            Err(Wait::Gone(reason)) => Err(self.close(failed(FailureKind::Permanent, reason))),
        }
    }

    /// The result of request `id` when `message` answers it. A request of the server is answered
    /// meanwhile; a notification, or the late answer to a request that reached its bound, is
    /// passed over.
    pub(super) fn answer_to<R: Asks>(
        &mut self,
        message: Message,
        id: &RequestId,
        failed: &dyn Fn(FailureKind, String) -> NoAnswer,
        budget: Budget,
        stop: &dyn Fn() -> bool,
    ) -> Result<Option<R::Result>, NoAnswer> {
        match message {
            Message::Response(response) if response.id == *id => {
                let result = response
                    .response_result
                    .map_err(|error| failed(response_kind(error.code), error.message))?;
                serde_json::from_value(result).map(Some).map_err(|error| {
                    failed(
                        FailureKind::Permanent,
                        format!("the answer has another form: {error}"),
                    )
                })
            }
            Message::Request(asked) => {
                self.answer_the_server(asked, budget, stop)?;
                Ok(None)
            }
            Message::Notification(_) | Message::Response(_) => Ok(None),
        }
    }
}
