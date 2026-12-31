//! Publishes an apply or recovery, retaining the displaced file until its digest is checked.

use std::os::fd::OwnedFd;

use rustix::fs::{AtFlags, unlinkat};
#[cfg(any(target_os = "linux", target_os = "macos"))]
use rustix::fs::{RenameFlags, renameat_with};
use rustix::io::Errno;

use super::{Replace, Target};

impl Target {
    /// Exchanges the staged bytes with the target after its last digest check. A conflicting save
    /// that landed before the exchange is put back. Writers with an open handle to the displaced
    /// inode can still write after the check of the displaced bytes.
    pub(in crate::change) fn replace(
        &self,
        bytes: &[u8],
        staging: &str,
        expected: &blake3::Hash,
        before_publish: &dyn Fn(),
    ) -> Result<(), Replace> {
        self.stage(bytes, staging)?;
        if let Err(fault) = self.check_digest(expected) {
            return Err(self.discard_unpublished(staging, fault));
        }
        before_publish();
        if let Err(error) = exchange(&self.folder, &self.name, staging) {
            return Err(self.discard_unpublished(staging, exchange_fault(error)));
        }
        if self.digest_at(staging) == Ok(*expected) && self.mode_at(staging) == Ok(self.mode()) {
            return remove_staged(&self.folder, staging)
                .map_err(|error| Replace::Published(format!("the displaced bytes remain at {staging}: {error}")));
        }
        self.reverse(bytes, staging)
    }

    /// Removes the named file only after moving the observed inode to a private staging name and
    /// verifying that it still holds the expected bytes.
    pub(in crate::change) fn remove(
        &self,
        staging: &str,
        expected: &blake3::Hash,
        expected_mode: u32,
        before_publish: &dyn Fn(),
    ) -> Result<(), Replace> {
        self.check_digest(expected)?;
        if self.mode() != expected_mode {
            return Err(Replace::Changed);
        }
        before_publish();
        move_noreplace(&self.folder, &self.name, staging).map_err(removal_fault)?;
        if self.digest_at(staging) == Ok(*expected) && self.mode_at(staging) == Ok(expected_mode) {
            return remove_staged(&self.folder, staging)
                .map_err(|error| Replace::Published(format!("the deleted bytes remain at {staging}: {error}")));
        }
        move_noreplace(&self.folder, staging, &self.name).map_err(|error| {
            Replace::Published(format!(
                "the changed file remains at {staging} because it could not return to its path: {error}"
            ))
        })?;
        Err(Replace::Changed)
    }

    pub(super) fn discard_unpublished(&self, staging: &str, fault: Replace) -> Replace {
        match remove_staged(&self.folder, staging) {
            Ok(()) => fault,
            Err(error) => Replace::Failed(format!(
                "{}. The unpublished staging file {staging} could not be removed: {error}",
                fault.reason("the target changed")
            )),
        }
    }

    /// Exchanges the staging file back with the target, so that the bytes that the exchange displaced
    /// return to the target. The staging name is kept if another save landed before the reversal.
    fn reverse(&self, bytes: &[u8], staging: &str) -> Result<(), Replace> {
        if let Err(error) = exchange(&self.folder, &self.name, staging) {
            return Err(Replace::Published(format!(
                "a concurrent save is kept at {staging} because the reverse exchange failed: {error}"
            )));
        }
        if self.digest_at(staging) != Ok(blake3::hash(bytes)) {
            return Err(Replace::Failed(format!(
                "a second concurrent save is kept at {staging}"
            )));
        }
        match remove_staged(&self.folder, staging) {
            Ok(()) => Err(Replace::Changed),
            Err(error) => Err(Replace::Failed(format!(
                "the concurrent save is back at its path, and staging file {staging} could not be removed: {error}"
            ))),
        }
    }
}

fn removal_fault(error: Errno) -> Replace {
    if error == Errno::NOENT {
        Replace::Changed
    } else {
        exchange_fault(error)
    }
}

/// Exchanges the staging name and the target name of one folder in one step.
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn exchange(folder: &OwnedFd, name: &str, staging: &str) -> Result<(), Errno> {
    renameat_with(folder, staging, folder, name, RenameFlags::EXCHANGE)
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn exchange(_folder: &OwnedFd, _name: &str, _staging: &str) -> Result<(), Errno> {
    Err(Errno::NOSYS)
}

pub(in crate::change) fn exchange_fault(error: Errno) -> Replace {
    let reason = format!("the target could not be exchanged: {error}");
    if [Errno::NOSYS, Errno::INVAL, Errno::NOTSUP, Errno::OPNOTSUPP].contains(&error) {
        Replace::Unsupported(reason)
    } else {
        Replace::Failed(reason)
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(in crate::change) fn move_noreplace(folder: &OwnedFd, from: &str, to: &str) -> Result<(), Errno> {
    renameat_with(folder, from, folder, to, RenameFlags::NOREPLACE)
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
pub(in crate::change) fn move_noreplace(_folder: &OwnedFd, _from: &str, _to: &str) -> Result<(), Errno> {
    Err(Errno::NOSYS)
}

fn remove_staged(folder: &OwnedFd, staging: &str) -> Result<(), Errno> {
    unlinkat(folder, staging, AtFlags::empty())
}
