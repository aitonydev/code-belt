//! The descriptor-relative targets of Unix: a folder and a file opened without following any link,
//! with an owned staging file beside the target.

use std::fs::File;
use std::io::{Read, Write};
use std::os::fd::OwnedFd;
use std::os::unix::fs::MetadataExt;

use code_contract::WorkspacePath;
use rustix::fs::{FileType, Mode, OFlags, fchmod, fstat, openat};
use rustix::io::Errno;

use super::{MAX_BYTES, Replace, TargetFault};

#[path = "target_folder.rs"]
mod folder;
pub(in crate::change) use folder::Root;
use folder::folder_of;

#[path = "target_publish.rs"]
mod publish;

#[path = "target_new_folders.rs"]
mod new_folders;
pub(in crate::change) use publish::{exchange_fault, move_noreplace};

/// One file that a change may write, read through its folder and checked for its kind.
pub(in crate::change) struct Target {
    folder: OwnedFd,
    name: String,
    mode: Mode,
    bits: u32,
    text: String,
}

impl Target {
    /// Opens the file, following no link on its path, and reads its text. It refuses a file that
    /// is not a regular file, that has another hard link, or that is not UTF-8.
    pub(in crate::change) fn open(root: &Root, file: &WorkspacePath) -> Result<Self, TargetFault> {
        let (folder, name) = folder_of(root, file)?;
        let fd = openat(
            &folder,
            name.as_str(),
            OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
            Mode::empty(),
        )
        .map_err(unsafe_open)?;
        let stat = fstat(&fd).map_err(unsafe_open)?;
        if FileType::from_raw_mode(stat.st_mode) != FileType::RegularFile {
            return Err(unsafe_reason("it is not a regular file"));
        }
        if stat.st_nlink != 1 {
            return Err(unsafe_reason(
                "it has another hard link, so a write would leave the old bytes behind",
            ));
        }
        if u64::try_from(stat.st_size).unwrap_or(u64::MAX) > MAX_BYTES {
            return Err(unsafe_reason("it is larger than the change reads"));
        }
        let handle = File::from(fd);
        let bits = handle
            .metadata()
            .map_err(|error| unsafe_reason(&error.to_string()))?
            .mode()
            & 0o7777;
        let bytes = bounded_bytes(&handle).map_err(TargetFault::Unsafe)?;
        let text = String::from_utf8(bytes).map_err(|_| unsafe_reason("it is not valid UTF-8"))?;
        Ok(Self { folder, name, mode: Mode::from_raw_mode(stat.st_mode), bits, text })
    }

    pub(in crate::change) fn text(&self) -> &str {
        &self.text
    }

    /// The permission bits of the target, as a receipt keeps them.
    pub(in crate::change) const fn mode(&self) -> u32 {
        self.bits
    }

    /// Creates the staging file beside the target and writes the bytes to it, flushed. The name must
    /// not exist, so a file of another call is never written. A failure after the creation removes it.
    fn stage(&self, bytes: &[u8], staging: &str) -> Result<(), Replace> {
        let fd = openat(
            &self.folder,
            staging,
            OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            self.mode,
        )
        .map_err(|error| Replace::Failed(format!("the staging file could not be created: {error}")))?;
        write_staged(fd, bytes, self.mode).map_err(|reason| self.discard_unpublished(staging, Replace::Failed(reason)))
    }

    /// Reads the target again, through its folder without following a link, and compares its digest
    /// with `expected`.
    fn check_digest(&self, expected: &blake3::Hash) -> Result<(), Replace> {
        match (self.digest_at(&self.name), self.mode_at(&self.name)) {
            (Ok(digest), Ok(mode)) if digest == *expected && mode == self.mode() => Ok(()),
            (Ok(_), Ok(_)) => Err(Replace::Changed),
            (Err(error), _) | (_, Err(error)) => Err(Replace::Failed(format!(
                "the target could not be read: {error}"
            ))),
        }
    }

    /// The digest of the bytes of a regular file of the target's folder, read without following a
    /// link. A file of another kind has no digest that a target can hold, so it is an error.
    fn digest_at(&self, name: &str) -> Result<blake3::Hash, String> {
        digest_of(&self.open_read(name)?)
    }

    fn mode_at(&self, name: &str) -> Result<u32, String> {
        self.open_read(name)?
            .metadata()
            .map(|metadata| metadata.mode() & 0o7777)
            .map_err(|error| error.to_string())
    }

    /// Opens a file of the target's folder for reading, following no link on its path.
    fn open_read(&self, name: &str) -> Result<File, String> {
        openat(
            &self.folder,
            name,
            OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
            Mode::empty(),
        )
        .map(File::from)
        .map_err(|error| error.to_string())
    }
}

/// The digest of the bytes of a regular file, read through its handle.
fn digest_of(handle: &File) -> Result<blake3::Hash, String> {
    let meta = handle.metadata().map_err(|error| error.to_string())?;
    if !meta.is_file() {
        return Err("it is not a regular file".to_owned());
    }
    if meta.nlink() != 1 || meta.len() > MAX_BYTES {
        return Err("it is too large or has another hard link".to_owned());
    }
    bounded_bytes(handle).map(|bytes| blake3::hash(&bytes))
}

fn bounded_bytes(handle: &File) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    handle
        .take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| error.to_string())?;
    if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > MAX_BYTES {
        return Err("it is larger than the change reads".to_owned());
    }
    Ok(bytes)
}

fn write_staged(fd: OwnedFd, bytes: &[u8], mode: Mode) -> Result<(), String> {
    fchmod(&fd, mode).map_err(|error| error.to_string())?;
    let mut handle = File::from(fd);
    handle
        .write_all(bytes)
        .and_then(|()| handle.sync_all())
        .map_err(|error| format!("the staged bytes could not be written: {error}"))
}

fn unsafe_open(error: Errno) -> TargetFault {
    if error == Errno::LOOP || error == Errno::NOTDIR {
        TargetFault::Unsafe("a link on its path cannot be followed by a change".to_owned())
    } else {
        TargetFault::Unsafe(error.to_string())
    }
}

fn unsafe_reason(reason: &str) -> TargetFault {
    TargetFault::Unsafe(reason.to_owned())
}

#[cfg(test)]
#[path = "target_unix_tests.rs"]
mod tests;
