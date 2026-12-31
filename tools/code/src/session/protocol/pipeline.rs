//! Asking many requests of one method with a window of them in flight. A server that works on
//! several requests at a time answers a window in about a third of the time that one request after
//! another takes: tsrs on 908 `references` took 1.55 ms each in turn and 0.42 ms each with 16 in
//! flight (measured on ait-docs, 7 December 2026).

use std::collections::HashMap;

use lsp_server::{Message, Request, RequestId, Response};
use lsp_types::notification::Cancel;
use lsp_types::request::Request as Asks;
use lsp_types::{CancelParams, NumberOrString};

use super::wait::Wait;
use crate::session::{Budget, FailureKind, NoAnswer, Session};

/// The requests sent and not yet answered, each with the place of its answer and its number, and
/// the answers so far.
pub(super) struct Flight<R: Asks> {
    waiting: HashMap<RequestId, (usize, i32)>,
    pub(super) answers: Vec<Option<R::Result>>,
}

impl<R: Asks> Flight<R> {
    pub(super) fn new(count: usize) -> Self {
        Self { waiting: HashMap::new(), answers: std::iter::repeat_with(|| None).take(count).collect() }
    }

    /// Records a request that was sent: its answer goes to `place`.
    pub(super) fn sent(&mut self, id: RequestId, place: usize, number: i32) {
        self.waiting.insert(id, (place, number));
    }

    /// Takes the answer of a response that answers a request in flight, and says whether it did.
    /// An error response, or an answer of another form, leaves its place empty: the caller asks
    /// that one alone and learns why it failed.
    pub(super) fn take(&mut self, response: Response) -> bool {
        let Some((place, _)) = self.waiting.remove(&response.id) else {
            return false;
        };
        if let Some(slot) = self.answers.get_mut(place) {
            *slot = response
                .response_result
                .ok()
                .and_then(|value| serde_json::from_value(value).ok());
        }
        true
    }

    pub(super) fn in_flight(&self) -> usize {
        self.waiting.len()
    }
}

fn failed<R: Asks>(kind: FailureKind, reason: &str) -> NoAnswer {
    NoAnswer::Failed(kind, format!("{}: {reason}", R::METHOD))
}

impl Session {
    /// Asks every request of `params`, at most `window` at a time, and returns the answers in the
    /// order of the requests. A request whose answer is an error has no answer here, and the
    /// caller asks it alone. The server's silence, its end or the caller's stop ends them all.
    pub(crate) fn request_pipelined<R: Asks>(
        &mut self,
        params: Vec<R::Params>,
        window: usize,
        stop: &dyn Fn() -> bool,
    ) -> Result<Vec<Option<R::Result>>, NoAnswer> {
        let mut flight = Flight::<R>::new(params.len());
        let mut queue = params.into_iter().enumerate();
        let mut budget = self.first_budget();
        loop {
            self.refill(&mut flight, &mut queue, window, budget, stop)?;
            if flight.in_flight() == 0 {
                return Ok(flight.answers);
            }
            let message = self.next_in_flight(&flight, budget, stop)?;
            if self.settle(&mut flight, message, budget, stop)? {
                budget = Budget::after(self.bound);
            }
        }
    }

    /// The budget of the first wait: a server that is still starting is given its start-up time.
    fn first_budget(&mut self) -> Budget {
        let budget = Budget::after(self.bound);
        self.startup
            .take()
            .map_or(budget, |startup| startup.earlier(budget))
    }

    /// Sends requests until `window` are in flight or none is left.
    fn refill<R: Asks>(
        &mut self,
        flight: &mut Flight<R>,
        queue: &mut impl Iterator<Item = (usize, R::Params)>,
        window: usize,
        budget: Budget,
        stop: &dyn Fn() -> bool,
    ) -> Result<(), NoAnswer> {
        while flight.in_flight() < window {
            let Some((place, params)) = queue.next() else {
                return Ok(());
            };
            let number = self.next_id;
            self.next_id += 1;
            let params =
                serde_json::to_value(params).map_err(|error| failed::<R>(FailureKind::Permanent, &error.to_string()))?;
            let id = RequestId::from(number);
            let message = Message::Request(Request::new(id.clone(), R::METHOD.to_owned(), params));
            self.send(&message, budget, stop)
                .map_err(|ending| match ending {
                    NoAnswer::Stopped => ending,
                    NoAnswer::Failed(kind, reason) => failed::<R>(kind, &reason),
                })?;
            flight.sent(id, place, number);
        }
        Ok(())
    }

    /// The next message while requests are in flight. When the caller says stop, the server is
    /// told to drop each of them.
    fn next_in_flight<R: Asks>(
        &mut self,
        flight: &Flight<R>,
        budget: Budget,
        stop: &dyn Fn() -> bool,
    ) -> Result<Message, NoAnswer> {
        match self.receive(budget, stop) {
            Ok(message) => Ok(message),
            Err(Wait::Stopped) => {
                for (_, number) in flight.waiting.values() {
                    let id = NumberOrString::Number(*number);
                    let _ = self.notify_within::<Cancel>(CancelParams { id }, budget, &|| false);
                }
                Err(NoAnswer::Stopped)
            }
            Err(Wait::Bound) => {
                let reason = format!("no answer within {} ms", self.bound.as_millis());
                Err(self.close(failed::<R>(FailureKind::Unsettled, &reason)))
            }
            Err(Wait::Gone(reason)) => Err(self.close(failed::<R>(FailureKind::Permanent, &reason))),
        }
    }

    /// Takes in one message: an answer is kept, a request of the server is answered, and a
    /// notification is passed over. `true`: an answer arrived, so the server is making progress.
    fn settle<R: Asks>(
        &mut self,
        flight: &mut Flight<R>,
        message: Message,
        budget: Budget,
        stop: &dyn Fn() -> bool,
    ) -> Result<bool, NoAnswer> {
        match message {
            Message::Response(response) => Ok(flight.take(response)),
            Message::Request(asked) => {
                self.answer_the_server(asked, budget, stop)?;
                Ok(false)
            }
            Message::Notification(_) => Ok(false),
        }
    }
}
