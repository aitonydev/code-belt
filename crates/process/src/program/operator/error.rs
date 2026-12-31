//! The reasons an operator executable is refused, and how each is told.

use std::io;
use std::path::PathBuf;

use ait_core::program::Sha256;

/// Why an operator executable was not admitted. Each refusal happens before anything is placed in
/// the store.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum AdmissionError {
    /// The source path is not absolute, so it could be resolved from the working folder.
    #[error("the operator's executable {} is not an absolute path", .0.display())]
    NotAbsolute(PathBuf),
    /// The source is not a regular file: a folder, a device or a pipe.
    #[error("the operator's executable {} is not a regular file", .0.display())]
    NotRegular(PathBuf),
    /// The source could not be opened or read.
    #[error("the operator's executable {} cannot be read: {reason}", .path.display())]
    Unreadable { path: PathBuf, reason: String },
    /// The source is larger than the admitted size.
    #[error("the operator's executable {} is larger than {limit} bytes", .path.display())]
    TooLarge { path: PathBuf, limit: u64 },
    /// The bytes of the source do not have the operator's digest.
    #[error("the operator's executable does not have its digest: expected {expected}, found {actual}")]
    Digest { expected: Sha256, actual: String },
    /// The store root or a folder beneath it is not private to this user, or is reached through a link,
    /// so nothing is read or placed beneath it.
    #[error("the operator's store at {} is not trusted: {reason}", .path.display())]
    Untrusted { path: PathBuf, reason: String },
    /// The admitted copy could not be placed in the store.
    #[error("the admitted executable could not be placed: {0}")]
    Store(String),
    /// The admitted copy no longer has the admitted digest, or is not a regular file.
    #[error("the admitted copy {} no longer has its digest", .0.display())]
    Changed(PathBuf),
    /// The admitted copy did not report the version that was expected.
    #[error("{0}")]
    Identity(String),
}

impl From<io::Error> for AdmissionError {
    fn from(error: io::Error) -> Self {
        Self::Store(error.to_string())
    }
}
