//! Admits an executable that the operator names by its SHA-256, from outside every checkout.
//!
//! The bytes that are hashed are the bytes that are copied: one handle opened without following a
//! link and without blocking reads the source once, and the copy is made from that buffer. A later
//! admission checks the source again, and a placed copy is never replaced: an entry with other bytes
//! is refused. No receipt beside a program counts as the operator's digest; only the expected digest
//! that the operator supplied does.
//!
//! Trust limit: the store root is resolved once to a path with no links in it, and every folder on that
//! resolved path is then checked without following a link. The store root and the folders beneath it
//! must belong to the user who runs the admission, and no other user, nor any group, may write them.
//! The copy is verified and launched at the resolved path only, so a link swapped in after admission is
//! never followed. The same user can still rewrite any file it owns, so a copy can be altered between
//! its check and its launch by that user's own processes. That case is outside this guarantee.

use std::path::{Path, PathBuf};

use ait_core::program::Sha256;

use super::Store;

mod error;

pub use error::AdmissionError;

#[cfg(unix)]
mod unix;

/// An executable that the operator names, with the SHA-256 that its bytes must have.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OperatorExecutable {
    source: PathBuf,
    sha256: Sha256,
}

impl OperatorExecutable {
    /// Names the source. The path must be absolute; its bytes are checked at admission.
    pub fn new(source: impl Into<PathBuf>, sha256: Sha256) -> Result<Self, AdmissionError> {
        let source = source.into();
        if !source.is_absolute() {
            return Err(AdmissionError::NotAbsolute(source));
        }
        Ok(Self { source, sha256 })
    }
}

/// The admitted copy of an operator executable: a read-only file in the store whose bytes have the
/// operator's digest. Only admission makes one, so the version check cannot run on a path that was
/// never admitted.
#[derive(Debug)]
pub struct AdmittedExecutable {
    root: PathBuf,
    path: PathBuf,
    sha256: Sha256,
}

impl AdmittedExecutable {
    /// The path of the admitted copy, inside the store.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Checks the admitted copy against the digest again, then runs `--version` on it and checks the
    /// version token that it prints against `expected`. A copy that changed is refused before any
    /// process starts.
    pub fn check_version(&self, expected: &str) -> Result<String, AdmissionError> {
        self.verify()?;
        super::identity::check(&self.path, expected).map_err(AdmissionError::Identity)
    }

    /// Checks the admitted copy against its digest, through the store folders beneath its root.
    pub fn verify(&self) -> Result<(), AdmissionError> {
        verify_copy(&self.root, self.sha256.as_str())
    }
}

impl Store {
    /// Admits the operator's executable into this store. The store root is resolved once, and the
    /// resolved path is trusted only when every folder on it is owned by this user or by root and no
    /// group can write it, and the store root and its folders are private to this user. The returned
    /// copy is at the resolved path, which is the path that is verified and launched. The bytes are read once from the source through one handle and checked against
    /// the operator's digest. The copy is published read-only into a private digest folder, without
    /// replacing an entry, and the entry is read back through its own handle before it is returned.
    /// The trust limit is stated in the module documentation.
    pub fn admit_operator_executable(&self, request: &OperatorExecutable) -> Result<AdmittedExecutable, AdmissionError> {
        let (root, path) = admit_source(self.root(), request)?;
        Ok(AdmittedExecutable { root, path, sha256: request.sha256.clone() })
    }
}

#[cfg(unix)]
fn admit_source(root: &Path, request: &OperatorExecutable) -> Result<(PathBuf, PathBuf), AdmissionError> {
    unix::admit(root, request)
}

#[cfg(unix)]
fn verify_copy(root: &Path, digest: &str) -> Result<(), AdmissionError> {
    unix::verify(root, digest)
}

#[cfg(not(unix))]
fn admit_source(root: &Path, _: &OperatorExecutable) -> Result<(PathBuf, PathBuf), AdmissionError> {
    Err(AdmissionError::Untrusted { path: root.to_owned(), reason: "operator admission needs a Unix host".to_owned() })
}

#[cfg(not(unix))]
fn verify_copy(root: &Path, _: &str) -> Result<(), AdmissionError> {
    Err(AdmissionError::Untrusted { path: root.to_owned(), reason: "operator admission needs a Unix host".to_owned() })
}
