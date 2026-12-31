//! The pinned TypeScript server's line-delimited requests and framed responses.

use std::io::{self, BufRead, Cursor, Read};
use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde_json::{Value, json};

use super::launch::Launch;
use super::owned_transport::SessionReadFailure;
use super::{Budget, FailureKind, NoAnswer, Session, SessionEnd, SessionStartFailure};

const FLAGS: &[&str] = &[
    "--serverMode",
    "partialSemantic",
    "--disableAutomaticTypingAcquisition",
    "--noGetErrOnBackgroundUpdate",
];
const RESPONSE_LIMIT: usize = 1024 * 1024;

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
enum Message {
    Event {},
    Response {
        request_seq: u32,
        command: String,
        success: bool,
        body: Option<Value>,
    },
}

pub(crate) struct TsServer {
    session: Session,
    budget: Budget,
}

impl TsServer {
    pub(crate) fn start(directory: &Path, node: &Path, entry: PathBuf, budget: Budget) -> Result<Self, SessionStartFailure> {
        Self::start_with(directory, node, entry, FLAGS, budget)
    }

    /// A server started with `flags` in place of the partial semantic mode of `start`.
    pub(crate) fn start_with(
        directory: &Path,
        node: &Path,
        entry: PathBuf,
        flags: &[&str],
        budget: Budget,
    ) -> Result<Self, SessionStartFailure> {
        let launch = Launch::bundle(node, entry, flags);
        let session = Session::from_launch(&launch, directory, budget)?;
        Ok(Self { session, budget })
    }

    pub(crate) fn end(self, budget: Budget) -> SessionEnd {
        self.session.end(budget)
    }

    pub(crate) fn request(
        &mut self,
        sequence: u32,
        command: &str,
        arguments: &Value,
        stop: &dyn Fn() -> bool,
    ) -> Result<Option<Value>, NoAnswer> {
        let request = json!({
            "seq": sequence, "type": "request", "command": command, "arguments": arguments
        });
        let mut bytes =
            serde_json::to_vec(&request).map_err(|error| NoAnswer::Failed(FailureKind::Permanent, error.to_string()))?;
        bytes.push(b'\n');
        (!stop()).then_some(()).ok_or(NoAnswer::Stopped)?;
        let transport = self.session.transport.as_mut().ok_or_else(|| {
            NoAnswer::Failed(
                FailureKind::Permanent,
                "the TypeScript server transport is closed".to_owned(),
            )
        })?;
        transport
            .write_bytes(&bytes, self.budget.deadline(), stop)
            .map_err(no_answer)?;
        loop {
            let Message::Response { request_seq, command: answered, success, body } = transport
                .read_with(self.budget.deadline(), stop, |frame| {
                    read_message(&mut Cursor::new(frame)).map_err(|error| error.to_string())
                })
                .map_err(no_answer)?
            else {
                continue;
            };
            if (request_seq, answered.as_str(), success) != (sequence, command, true) {
                return Err(NoAnswer::Failed(
                    FailureKind::Permanent,
                    format!("TypeScript server did not answer {command}"),
                ));
            }
            return Ok(body);
        }
    }
}

fn read_message(reader: &mut impl BufRead) -> io::Result<Message> {
    let invalid = || io::Error::other("invalid TypeScript server frame");
    let mut header = String::new();
    let mut bounded = (&mut *reader).take(64);
    // tsserver sends a trailing newline with each JSON body.
    bounded.read_line(&mut header)?;
    let size = header
        .strip_prefix("Content-Length: ")
        .and_then(|line| line.strip_suffix("\r\n"))
        .and_then(|length| length.parse::<usize>().ok())
        .filter(|length| *length <= RESPONSE_LIMIT)
        .ok_or_else(invalid)?;
    let mut separator = [0; 2];
    bounded.read_exact(&mut separator)?;
    if separator != *b"\r\n" {
        return Err(invalid());
    }
    let mut body = vec![0; size];
    reader.read_exact(&mut body)?;
    serde_json::from_slice(&body).map_err(io::Error::other)
}

fn no_answer(failure: SessionReadFailure) -> NoAnswer {
    match failure {
        SessionReadFailure::Interrupted(ait_process::Stop::Cancelled)
        | SessionReadFailure::Ended(
            ait_process::Settlement::Stopped {
                reason: ait_process::ChildStop::Operation(ait_process::Stop::Cancelled), ..
            }
            | ait_process::Settlement::Unsettled {
                reason: ait_process::ChildStop::Operation(ait_process::Stop::Cancelled), ..
            },
        ) => NoAnswer::Stopped,
        other => NoAnswer::Failed(
            FailureKind::Permanent,
            format!("the TypeScript server did not answer: {other:?}"),
        ),
    }
}

#[cfg(test)]
#[path = "../../tests/process/internal/tsserver.rs"]
mod process;

#[cfg(test)]
mod tests {
    use super::{Message, RESPONSE_LIMIT, read_message};

    #[test]
    fn reads_adjacent_frames_with_the_newline_inside_the_body() {
        let event = "{\"type\":\"event\"}\n";
        let response = "{\"type\":\"response\",\"request_seq\":2,\"command\":\"definition\",\"success\":true,\"body\":[]}\n";
        let wire = format!(
            "Content-Length: {}\r\n\r\n{event}Content-Length: {}\r\n\r\n{response}",
            event.len(),
            response.len()
        );
        let mut wire = wire.as_bytes();
        assert!(matches!(read_message(&mut wire), Ok(Message::Event {})));
        assert!(matches!(
            read_message(&mut wire),
            Ok(Message::Response { request_seq: 2, success: true, .. })
        ));
    }

    #[test]
    fn refuses_oversized_and_truncated_frames() {
        let oversized = format!("Content-Length: {}\r\n\r\n", RESPONSE_LIMIT + 1);
        assert!(read_message(&mut oversized.as_bytes()).is_err());
        assert!(read_message(&mut &b"Content-Length: 6\r\n\r\n{}"[..]).is_err());
    }
}
