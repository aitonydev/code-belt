//! One request and response on a keeper connection.

use std::io::{self, BufRead, BufReader, Read};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use ait_core::Outcome;
use code_contract::{ChangeRename, Refusal};
use serde::Serialize;

use super::super::control;
use super::super::wire::{self, Message, Question, Reply, caller_gone};
use super::{Keeper, POLL, SETTLE_BOUND};
use crate::session::{Budget, SessionPolicy};
use crate::{Admission, Code};

/// The most one caller may send in its message. A longer line is refused, not read to its end.
const LINE_LIMIT: u64 = 1024 * 1024;

/// How long an admitted caller may take to send its message.
const LINE_BOUND: Duration = Duration::from_secs(5);

/// How long a refused caller may take to send its message, before the refusal is written. A message
/// that arrives later is refused without its line having been read.
const REFUSAL_LINE_BOUND: Duration = Duration::from_millis(100);

/// Turns away a caller past the limit. Its message is read first, within a short bound, so that
/// closing the connection does not reset it before the caller reads the reply.
pub(super) fn turn_away(stream: &UnixStream, inflight: u32) {
    let _ = stream.set_read_timeout(Some(REFUSAL_LINE_BOUND));
    let mut line = String::new();
    let _ = BufReader::new(stream.take(LINE_LIMIT)).read_line(&mut line);
    later(
        stream,
        format!("the keeper is at its limit of {inflight} questions in flight; ask again"),
    );
}

fn later(stream: &UnixStream, reason: String) {
    wire::send(stream, &Reply::<()>::Later(reason));
}

/// Reads an admitted line in short waits under one request deadline, so drain can release its slot.
struct AdmittedLine<'a> {
    keeper: &'a Keeper,
    stream: &'a UnixStream,
    budget: Budget,
}

impl<'a> AdmittedLine<'a> {
    fn new(keeper: &'a Keeper, stream: &'a UnixStream) -> Self {
        Self { keeper, stream, budget: Budget::after(LINE_BOUND) }
    }
}

impl Read for AdmittedLine<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if buffer.is_empty() {
            return Ok(0);
        }
        loop {
            if self.keeper.draining.load(Ordering::SeqCst) {
                return Err(io::ErrorKind::ConnectionAborted.into());
            }
            let left = self.budget.left();
            if left.is_zero() {
                return Err(io::ErrorKind::TimedOut.into());
            }
            self.stream.set_read_timeout(Some(POLL.min(left)))?;
            let read = self.stream.read(buffer);
            if self.keeper.draining.load(Ordering::SeqCst) {
                return Err(io::ErrorKind::ConnectionAborted.into());
            }
            match read {
                Err(error)
                    if matches!(
                        error.kind(),
                        io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
                    ) => {}
                result => return result,
            }
        }
    }
}

/// Answers one message: a question with the kept servers, their status, or their stop. A question
/// stops when its caller has gone or when the service drains.
pub(super) fn answer(keeper: &Keeper, stream: &UnixStream) {
    respond(keeper, stream, AdmittedLine::new(keeper, stream));
}

/// Answers one message while the keeper drains: a control as before, while a question is told to
/// come again, to the next keeper. The read is bounded, so a caller that sends nothing cannot hold
/// its slot, and the drain cannot wait on it forever.
pub(super) fn answer_draining(keeper: &Keeper, stream: &UnixStream) {
    if stream.set_read_timeout(Some(LINE_BOUND)).is_ok() {
        respond(keeper, stream, stream);
    }
}

fn respond(keeper: &Keeper, stream: &UnixStream, message: impl Read) {
    let mut line = String::new();
    if BufReader::new(message.take(LINE_LIMIT))
        .read_line(&mut line)
        .is_err()
    {
        return;
    }
    match serde_json::from_str(&line) {
        Ok(Message::Ask { workspace, question }) => ask(keeper, stream, workspace, question),
        Ok(Message::Status) => reply(
            stream,
            control::status(keeper.servers.status(), keeper.limits),
        ),
        Ok(Message::Stop { workspace }) => {
            let ended = keeper
                .servers
                .stop(Some(&workspace), Budget::after(SETTLE_BOUND));
            reply(stream, control::stop(ended));
        }
        Err(error) => refuse(
            stream,
            format!("the keeper could not read the question: {error}"),
        ),
    }
}

fn ask(keeper: &Keeper, stream: &UnixStream, workspace: PathBuf, question: Question) {
    if keeper.draining.load(Ordering::SeqCst) {
        return later(
            stream,
            "the keeper is draining and will not start a provider".to_owned(),
        );
    }
    let watched = match watched(stream) {
        Ok(watched) => watched,
        Err(error) => {
            return refuse(
                stream,
                format!("the keeper could not watch the caller: {error}"),
            );
        }
    };
    let gone = || keeper.draining.load(Ordering::SeqCst) || caller_gone(&watched);
    match Code::open(&Admission { workspace, sessions: SessionPolicy::Call }) {
        Ok(code) => answer_question(
            &code.sharing(Arc::clone(&keeper.servers)),
            stream,
            question,
            &gone,
        ),
        Err(refusal) => reply(stream, Outcome::<(), (), Refusal>::Refused { refusal }),
    }
}

/// The connection of a caller, read only to see it close.
fn watched(stream: &UnixStream) -> io::Result<UnixStream> {
    let watched = stream.try_clone()?;
    watched.set_nonblocking(true)?;
    Ok(watched)
}

fn answer_question(code: &Code, stream: &UnixStream, question: Question, gone: &dyn Fn() -> bool) {
    match question {
        Question::Refs(request) => reply(stream, code.refs(&request, gone)),
        Question::Uses(request) => reply(stream, code.uses(&request, gone)),
        Question::Find(request) => reply(stream, code.find(&request, gone)),
        Question::Show(request) => reply(stream, code.show(&request)),
        Question::Reach(request) => reply(stream, code.reach(&request, gone)),
        Question::Unused(request) => reply(stream, code.unused(&request, gone)),
        Question::Probe(request) => reply(stream, code.probe(&request, gone)),
        // The keeper plans and never writes: the caller applies what it was given.
        Question::PlanRename(request) => {
            let planned = ChangeRename { apply: false, ..request };
            reply(stream, code.change_rename(&planned, gone));
        }
    }
}

fn reply<T: Serialize>(stream: &UnixStream, answer: T) {
    wire::send(stream, &Reply::Answer(answer));
}

fn refuse(stream: &UnixStream, reason: String) {
    wire::send(stream, &Reply::<()>::Refused(reason));
}
