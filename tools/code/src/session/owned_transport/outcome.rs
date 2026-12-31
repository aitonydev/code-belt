use ait_process::{Settlement as ChildSettlement, StartError as ChildStartError, Stop};

use super::transport::SessionTransport;

#[derive(Debug)]
pub(in crate::session) enum SessionStartFailure {
    Process(ChildStartError),
    Started {
        detail: String,
        ending: ChildSettlement,
        owner: Box<SessionTransport>,
    },
}

#[derive(Debug, Eq, PartialEq)]
pub(in crate::session) enum SessionReadFailure {
    Interrupted(Stop),
    Ended(ChildSettlement),
    Eof,
    Truncated,
    Malformed(String),
    Decode {
        detail: String,
        ending: ChildSettlement,
    },
    BufferLimit {
        limit: usize,
        ending: ChildSettlement,
    },
}

#[derive(Debug)]
pub(in crate::session) enum SessionEnd {
    Settled(ChildSettlement),
    Unsettled {
        ending: ChildSettlement,
        owner: Box<SessionTransport>,
    },
}
