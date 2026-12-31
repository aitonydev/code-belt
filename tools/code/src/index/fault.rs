//! Why the index of a workspace could not give or keep its facts. A fault is never an empty
//! answer: the caller says that the facts are pending, and names the fault.

use std::fmt;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum IndexFault {
    /// Another writer holds the index of this workspace; this one does not wait for it.
    Busy,
    /// The index could not be read or written, for the stated reason.
    Failed(String),
}

impl fmt::Display for IndexFault {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Busy => out.write_str("another writer holds the index of this workspace"),
            Self::Failed(reason) => write!(out, "the index could not be used: {reason}"),
        }
    }
}
