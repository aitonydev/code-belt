//! Notifications: a message with no answer, written within the session's bound.

use lsp_server::{Message, Notification};
use lsp_types::notification::Notification as Tells;

use crate::session::{Budget, FailureKind, NoAnswer, Session};

impl Session {
    pub(crate) fn notify<N: Tells>(&mut self, params: N::Params) -> Result<(), String> {
        self.notify_stoppable::<N>(params, &|| false)
            .map_err(|failure| match failure {
                NoAnswer::Failed(_, reason) => reason,
                NoAnswer::Stopped => format!("{}: the write was stopped", N::METHOD),
            })
    }

    /// Sends a notification within the session's bound. A stopped partial write closes the
    /// session before returning because the server cannot read another frame on that stream.
    pub(crate) fn notify_stoppable<N: Tells>(&mut self, params: N::Params, stop: &dyn Fn() -> bool) -> Result<(), NoAnswer> {
        self.notify_within::<N>(params, Budget::after(self.bound), stop)
    }

    pub(super) fn notify_within<N: Tells>(
        &mut self,
        params: N::Params,
        budget: Budget,
        stop: &dyn Fn() -> bool,
    ) -> Result<(), NoAnswer> {
        let params =
            serde_json::to_value(params).map_err(|error| NoAnswer::Failed(FailureKind::Permanent, error.to_string()))?;
        let message = Message::Notification(Notification::new(N::METHOD.to_owned(), params));
        if stop() {
            return Err(NoAnswer::Stopped);
        }
        self.send(&message, budget, stop)
            .map_err(|failure| match failure {
                NoAnswer::Failed(kind, reason) => NoAnswer::Failed(kind, format!("{}: {reason}", N::METHOD)),
                NoAnswer::Stopped => failure,
            })
    }
}
