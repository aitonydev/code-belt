//! The lock files that a compiler may rewrite while it checks a change. A check leaves the project
//! as the change left it, and it never undoes what somebody else saves while it runs.
//!
//! - Cargo updates a `Cargo.lock` that lags its manifest and creates a missing one, so it is given
//!   a private copy. Cargo before 1.97 reads no other path and works on the project's own.
//! - Go adds missing checksums to `go.work.sum`, and under `-mod=mod` it rewrites `go.mod` and
//!   `go.sum`. Each is read before the run and put back after it.

use std::ffi::OsString;
use std::fs::{self, Permissions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use tempfile::TempDir;

use crate::provider::{LOCK_PATH, Language, cargo_folder, workspace_lock};

/// How the lock files of a check are kept from its runs.
pub(super) enum Locks {
    /// The compiler writes none.
    Unwritten,
    /// Cargo resolves into a private copy.
    Private,
    /// These files are put back.
    Restored(Vec<PathBuf>),
}

impl Locks {
    /// `flags` gives the flags that every Go command is given.
    pub(super) fn of(root: &Path, language: Language, flags: impl Fn() -> String) -> Self {
        match language {
            Language::Rust => Self::Private,
            Language::Go => Self::Restored(go_files(root, &flags())),
            _ => Self::Unwritten,
        }
    }

    pub(super) fn hold(&self, root: &Path, stop: &dyn Fn() -> bool) -> io::Result<Held> {
        Ok(match self {
            Self::Unwritten => Held { private: None, files: Vec::new() },
            Self::Private => Held { private: Some(private_copy(root, stop)?), files: Vec::new() },
            Self::Restored(paths) => Held {
                private: None,
                files: paths
                    .iter()
                    .map(|path| Ok((path.clone(), lock(path)?)))
                    .collect::<io::Result<_>>()?,
            },
        })
    }
}

/// The files that a Go command under `flags` may write, in the checked folder and above it, since a
/// workspace keeps its own at its root.
fn go_files(root: &Path, flags: &str) -> Vec<PathBuf> {
    let names: &[&str] = if flags
        .split_whitespace()
        .any(|flag| flag.trim_start_matches('-') == "mod=mod")
    {
        &["go.mod", "go.sum", "go.work.sum"]
    } else {
        &["go.work.sum"]
    };
    root.ancestors()
        .flat_map(|at| names.iter().map(|name| at.join(name)))
        .collect()
}

/// A new folder with the workspace's `Cargo.lock` as it stands. It is empty when the workspace has
/// none, and when Cargo cannot say where it is: the check then fails with Cargo's own message.
fn private_copy(root: &Path, stop: &dyn Fn() -> bool) -> io::Result<TempDir> {
    let folder = tempfile::tempdir()?;
    let source = cargo_folder(root).and_then(|at| workspace_lock(&at, stop));
    if let Some(held) = source.ok().map(|path| lock(&path)).transpose()?.flatten() {
        fs::write(folder.path().join("Cargo.lock"), held.bytes)?;
    }
    Ok(folder)
}

/// The lock files as they were before a run.
pub(super) struct Held {
    private: Option<TempDir>,
    files: Vec<(PathBuf, Option<Lock>)>,
}

#[derive(PartialEq, Eq)]
struct Lock {
    bytes: Vec<u8>,
    permissions: Permissions,
}

impl Held {
    /// The variable that a run is given for its private lock.
    pub(super) fn variable(&self) -> Option<(&'static str, OsString)> {
        self.private
            .as_ref()
            .map(|folder| (LOCK_PATH, folder.path().join("Cargo.lock").into_os_string()))
    }

    /// Puts back each file that no longer holds what it held, and removes each that appeared.
    pub(super) fn put_back(self) -> io::Result<()> {
        for (path, before) in self.files {
            if lock(&path)? != before {
                put(&path, before)?;
            }
        }
        Ok(())
    }
}

fn lock(path: &Path) -> io::Result<Option<Lock>> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(Lock {
            bytes,
            permissions: fs::metadata(path)?.permissions(),
        })),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

/// Replaces the file at `path` in one step, through a link when the path is one.
fn put(path: &Path, before: Option<Lock>) -> io::Result<()> {
    let Some(before) = before else {
        return fs::remove_file(path);
    };
    let target = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let folder = target.parent().ok_or(io::ErrorKind::InvalidInput)?;
    let mut staged = tempfile::NamedTempFile::new_in(folder)?;
    staged.write_all(&before.bytes)?;
    staged.as_file().set_permissions(before.permissions)?;
    staged
        .persist(target)
        .map(drop)
        .map_err(|error| error.error)
}

#[cfg(test)]
#[path = "../../tests/process/internal/change_locks.rs"]
mod process;
