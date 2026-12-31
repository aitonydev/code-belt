//! The lines between a caller and the service: one message on the way in, and one reply on the way
//! back. Each is one line of JSON, so that a reader ends it at the newline. Both ends are the same
//! build, because the folder of a service is named for its executable.

use std::io::{ErrorKind, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::time::Duration;

use code_contract::{ChangeRename, Find, Probe, ProbeName, Reach, Refs, Show, Unused, Uses};
use serde::{Deserialize, Serialize};

/// How long the service may wait to write an answer to a caller that does not read it.
const WRITE_BOUND: Duration = Duration::from_secs(5);

/// What a caller sends to the service: a question, or a control of the kept servers.
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Message {
    Ask {
        workspace: PathBuf,
        question: Question,
    },
    /// The servers that the keeper holds.
    Status,
    /// The end of one workspace's servers, observed to settle.
    Stop { workspace: PathBuf },
}

/// Every question that the keeper answers. None of them writes a file.
#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Question {
    Refs(Refs),
    Uses(Uses),
    Find(Find),
    Show(Show),
    Reach(Reach),
    Unused(Unused),
    Probe(Probe),
    /// The plan of a rename. The keeper refuses to apply it.
    PlanRename(ChangeRename),
}

impl Question {
    /// Whether the answer can need a language server. The others gain only what a running keeper has
    /// read already, so no keeper starts for them.
    pub(super) const fn may_need_a_server(&self) -> bool {
        match self {
            Self::Find(find) => matches!(find, Find::Place { .. }),
            Self::Probe(probe) => !matches!(probe.name, ProbeName::Coupling),
            Self::Refs(_) | Self::Uses(_) | Self::Show(_) | Self::Reach(_) | Self::Unused(_) | Self::PlanRename(_) => true,
        }
    }
}

/// What the service writes back.
#[derive(Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Reply<T> {
    Answer(T),
    /// The message was not taken now, for this reason: the caller may send it again.
    Later(String),
    /// The message cannot be answered, for this reason.
    Refused(String),
}

/// Writes one reply as one line. A caller that does not read it within `WRITE_BOUND` gets none.
pub(super) fn send<T: Serialize>(stream: &UnixStream, reply: &Reply<T>) {
    let Ok(mut text) = serde_json::to_string(reply) else {
        return;
    };
    text.push('\n');
    // A message that was read without blocking leaves the connection in that mode.
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_write_timeout(Some(WRITE_BOUND));
    let mut writer = stream;
    let _ = writer.write_all(text.as_bytes());
}

/// Whether the caller at the other end of `stream`, which does not block, closed it. A caller
/// sends nothing after its question, so a read that gives no byte is the end.
pub(super) fn caller_gone(mut stream: &UnixStream) -> bool {
    let mut byte = [0_u8; 1];
    match stream.read(&mut byte) {
        Ok(read) => read == 0,
        Err(error) => error.kind() != ErrorKind::WouldBlock,
    }
}
