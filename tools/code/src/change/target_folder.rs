//! Opens the folders that own change targets and settles abandoned staging files.

use std::fs::File;
use std::io::Write;
use std::os::fd::OwnedFd;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::Path;

use code_contract::WorkspacePath;
use rustix::fs::{AtFlags, Mode, OFlags, openat, unlinkat};
use rustix::io::{Errno, dup};

use super::{MAX_BYTES, Replace, TargetFault, bounded_bytes, digest_of, move_noreplace, unsafe_open, unsafe_reason};

/// The workspace folder, open for descriptor-relative access.
pub(in crate::change) struct Root {
    fd: OwnedFd,
}

impl Root {
    pub(in crate::change) fn open(path: &Path) -> Result<Self, TargetFault> {
        let fd = rustix::fs::open(
            path,
            OFlags::DIRECTORY | OFlags::RDONLY | OFlags::CLOEXEC,
            Mode::empty(),
        )
        .map_err(|error| unsafe_target(path, error))?;
        Ok(Self { fd })
    }

    pub(in crate::change) fn require_absent(&self, file: &WorkspacePath) -> Result<(), TargetFault> {
        let Some((folder, name)) = present_folder_of(self, file)? else {
            return Ok(());
        };
        match rustix::fs::statat(&folder, name.as_str(), AtFlags::SYMLINK_NOFOLLOW) {
            Err(Errno::NOENT) => Ok(()),
            Err(error) => Err(unsafe_open(error)),
            Ok(_) => Err(unsafe_reason("a file is already there")),
        }
    }

    pub(in crate::change) fn is_absent(&self, file: &WorkspacePath) -> Result<bool, TargetFault> {
        let Some((folder, name)) = present_folder_of(self, file)? else {
            return Ok(true);
        };
        match rustix::fs::statat(&folder, name.as_str(), AtFlags::SYMLINK_NOFOLLOW) {
            Err(Errno::NOENT) => Ok(true),
            Err(error) => Err(unsafe_open(error)),
            Ok(_) => Ok(false),
        }
    }

    pub(in crate::change) fn read_state(&self, file: &WorkspacePath) -> Result<Option<(Vec<u8>, u32)>, TargetFault> {
        let Some((_, fd)) = open_present(self, file, None)? else {
            return Ok(None);
        };
        let handle = File::from(fd);
        let meta = handle
            .metadata()
            .map_err(|error| unsafe_reason(&error.to_string()))?;
        let refused = [
            (!meta.is_file(), "it is not a regular file"),
            (meta.nlink() != 1, "it has another hard link"),
            (meta.len() > MAX_BYTES, "it is larger than the change reads"),
        ];
        if let Some((_, reason)) = refused.into_iter().find(|(fails, _)| *fails) {
            return Err(unsafe_reason(reason));
        }
        let bytes = bounded_bytes(&handle).map_err(|reason| unsafe_reason(&reason))?;
        Ok(Some((bytes, meta.mode() & 0o7777)))
    }

    /// Creates a file by publishing a flushed staging file only while the target path is absent.
    pub(in crate::change) fn create(
        &self,
        file: &WorkspacePath,
        bytes: &[u8],
        mode: u32,
        staging: &str,
    ) -> Result<(), Replace> {
        if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > MAX_BYTES {
            return Err(Replace::Failed(
                "the planned file is larger than the change reads".to_owned(),
            ));
        }
        let (folder, name) = folder_of(self, file).map_err(|fault| Replace::Failed(fault.reason()))?;
        let fd = openat(
            &folder,
            staging,
            OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::RUSR | Mode::WUSR,
        )
        .map_err(|error| Replace::Failed(format!("the staging file could not be created: {error}")))?;
        let written = write_staging(fd, bytes, mode);
        if let Err(reason) = written {
            let _ = unlinkat(&folder, staging, AtFlags::empty());
            return Err(Replace::Failed(reason));
        }
        if let Err(error) = move_noreplace(&folder, staging, &name) {
            let _ = unlinkat(&folder, staging, AtFlags::empty());
            return Err(if error == Errno::EXIST {
                Replace::Changed
            } else {
                super::exchange_fault(error)
            });
        }
        Ok(())
    }

    /// Removes the staging file that an interrupted change or recovery left beside `file`. It is removed
    /// only when it holds one of `known`, the digests that the receipt names: a file with other bytes
    /// may hold a save, so it is kept, and the refusal names it. A file that is absent is not an error.
    pub(in crate::change) fn unlink_staged(
        &self,
        file: &WorkspacePath,
        name: &str,
        known: &[blake3::Hash],
    ) -> Result<(), TargetFault> {
        let Some((folder, fd)) = open_present(self, file, Some(name))? else {
            return Ok(());
        };
        match digest_of(&File::from(fd)) {
            Ok(digest) if known.contains(&digest) => unlinkat(&folder, name, AtFlags::empty()).map_err(unsafe_open),
            _ => Err(TargetFault::Unsafe(format!(
                "the staging file {name} holds other bytes than the receipt names, so it was kept"
            ))),
        }
    }
}

fn write_staging(fd: OwnedFd, bytes: &[u8], mode: u32) -> Result<(), String> {
    let mut handle = File::from(fd);
    handle
        .write_all(bytes)
        .map_err(|error| format!("the staged bytes could not be written: {error}"))?;
    handle
        .set_permissions(std::fs::Permissions::from_mode(mode))
        .map_err(|error| error.to_string())?;
    handle.sync_all().map_err(|error| error.to_string())
}

/// The folder of a file, opened without following any link, and the file's own name.
pub(super) fn folder_of(root: &Root, file: &WorkspacePath) -> Result<(OwnedFd, String), TargetFault> {
    walk(root, file).map_err(unsafe_open)
}

/// The folder of a file and its name, or none when a folder on its path does not exist: then the
/// file does not exist either.
fn present_folder_of(root: &Root, file: &WorkspacePath) -> Result<Option<(OwnedFd, String)>, TargetFault> {
    match walk(root, file) {
        Ok(found) => Ok(Some(found)),
        Err(Errno::NOENT) => Ok(None),
        Err(error) => Err(unsafe_open(error)),
    }
}

/// Opens `name` in the folder of `file`, or `file` itself, read only and without following a link;
/// none when the folder or the file is absent.
fn open_present(root: &Root, file: &WorkspacePath, name: Option<&str>) -> Result<Option<(OwnedFd, OwnedFd)>, TargetFault> {
    let Some((folder, own)) = present_folder_of(root, file)? else {
        return Ok(None);
    };
    let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
    match openat(&folder, name.unwrap_or(&own), flags, Mode::empty()) {
        Ok(fd) => Ok(Some((folder, fd))),
        Err(Errno::NOENT) => Ok(None),
        Err(error) => Err(unsafe_open(error)),
    }
}

fn walk(root: &Root, file: &WorkspacePath) -> Result<(OwnedFd, String), Errno> {
    let mut parts: Vec<&str> = file.as_str().split('/').collect();
    let name = parts.pop().ok_or(Errno::INVAL)?.to_owned();
    let mut folder = dup(&root.fd)?;
    for part in parts {
        folder = openat(
            &folder,
            part,
            OFlags::DIRECTORY | OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::empty(),
        )?;
    }
    Ok((folder, name))
}

fn unsafe_target(path: &Path, error: Errno) -> TargetFault {
    TargetFault::Unsafe(format!("{}: {error}", path.display()))
}
