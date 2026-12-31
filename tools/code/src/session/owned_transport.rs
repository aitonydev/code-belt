mod frame;
mod outcome;
mod pending;
mod pipe;
mod transport;

pub(in crate::session) use outcome::{SessionEnd, SessionReadFailure, SessionStartFailure};
pub(crate) use pending::PendingSession;
pub(in crate::session) use transport::{Discarded, SessionTransport};

#[cfg(test)]
#[path = "../../tests/process/internal/owned_transport.rs"]
mod process;
