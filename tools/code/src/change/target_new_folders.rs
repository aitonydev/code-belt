//! The folders that a change creates for a file it moves or creates, and their removal by a
//! recovery, and the folders that a move leaves empty. A folder is created only where none exists,
//! and removed only while it is empty.

use code_contract::WorkspacePath;
use std::os::fd::OwnedFd;
use std::path::Path;

use rustix::fs::{AtFlags, Dir, FileType, Mode, OFlags, mkdirat, openat, unlinkat};
use rustix::io::Errno;

use super::folder::{Root, folder_of};
use super::{Replace, TargetFault, unsafe_open};

/// The folder where Python keeps the modules that it compiled.
const BYTECODE: &str = "__pycache__";

impl Root {
    /// The folders on the path of `file` that do not exist, parents first.
    pub(in crate::change) fn missing_folders(&self, file: &WorkspacePath) -> Result<Vec<WorkspacePath>, TargetFault> {
        let path = Path::new(file.as_str());
        let mut folders: Vec<_> = path
            .ancestors()
            .skip(1)
            .filter_map(|folder| folder.to_str())
            .filter(|folder| !folder.is_empty())
            .collect();
        folders.reverse();
        let mut missing = Vec::new();
        for folder in folders {
            let folder =
                WorkspacePath::parse(folder).map_err(|_| TargetFault::Unsafe(format!("{folder} is not a workspace path")))?;
            if !missing.is_empty() || self.is_absent(&folder)? {
                missing.push(folder);
            }
        }
        Ok(missing)
    }

    /// Creates each folder in order, parents first, or names the first that it could not create.
    pub(in crate::change) fn make_folders(&self, folders: &[WorkspacePath]) -> Result<(), (WorkspacePath, Replace)> {
        folders.iter().try_for_each(|folder| {
            self.make_folder(folder)
                .map_err(|replace| (folder.clone(), replace))
        })
    }

    /// Creates one folder whose parent exists. A folder that appeared since the plan stops the change.
    fn make_folder(&self, folder: &WorkspacePath) -> Result<(), Replace> {
        let (parent, name) = folder_of(self, folder).map_err(|fault| Replace::Failed(fault.reason()))?;
        match mkdirat(&parent, name.as_str(), Mode::from_raw_mode(0o777)) {
            Ok(()) => Ok(()),
            Err(Errno::EXIST) => Err(Replace::Changed),
            Err(error) => Err(Replace::Failed(format!(
                "the folder {folder} could not be created: {error}"
            ))),
        }
    }

    /// Creates the folders on the path of `file` that do not exist, as a recovery needs when the
    /// change left its folder empty.
    pub(in crate::change) fn restore_folders(&self, file: &WorkspacePath) -> Result<(), Replace> {
        let missing = self
            .missing_folders(file)
            .map_err(|fault| Replace::Failed(fault.reason()))?;
        self.make_folders(&missing).map_err(|(_, replace)| replace)
    }

    /// Removes each folder on the path of `file` that is empty, the nearest first. A folder that holds
    /// something, or that cannot be removed, stays: an empty folder names nothing.
    pub(in crate::change) fn remove_left_folders(&self, file: &WorkspacePath) {
        for folder in Path::new(file.as_str()).ancestors().skip(1) {
            let folder = folder
                .to_str()
                .and_then(|folder| WorkspacePath::parse(folder).ok());
            if !folder.is_some_and(|folder| matches!(self.remove_folder(&folder), Ok(true))) {
                return;
            }
        }
    }

    /// Removes the empty folders under `folder`, and `folder` itself when nothing else is left in it.
    /// A folder move carries only files, and Git lists no empty folder, so one left behind would keep
    /// the old folder there. A folder that holds a file, or that cannot be read, stays.
    pub(in crate::change) fn remove_empty_tree(&self, folder: &WorkspacePath) {
        let entries = self.entries(folder).into_iter();
        for (name, _) in entries.filter(|(name, kind)| *kind == FileType::Directory && name != BYTECODE) {
            if let Ok(child) = WorkspacePath::parse(&format!("{folder}/{name}")) {
                self.remove_empty_tree(&child);
            }
        }
        self.remove_lone_bytecode(folder);
        // Refused while the folder holds something, which is what keeps it.
        let _ = self.remove_folder(folder);
    }

    /// Removes the `__pycache__` that is all that is left in `folder`, when it holds only compiled
    /// modules: Python writes them again from their sources. Any other file keeps it.
    fn remove_lone_bytecode(&self, folder: &WorkspacePath) {
        let left = self.entries(folder);
        if !matches!(left.as_slice(), [(name, FileType::Directory)] if name == BYTECODE) {
            return;
        }
        let Ok(cache) = WorkspacePath::parse(&format!("{folder}/{BYTECODE}")) else {
            return;
        };
        let files = self.entries(&cache);
        let compiled = |(name, kind): &(String, FileType)| {
            *kind == FileType::RegularFile
                && Path::new(name)
                    .extension()
                    .is_some_and(|extension| extension == "pyc")
        };
        if let Some(open) = self
            .open_folder(&cache)
            .filter(|_| files.iter().all(compiled))
        {
            for (name, _) in &files {
                let _ = unlinkat(&open, name.as_str(), AtFlags::empty());
            }
            let _ = self.remove_folder(&cache);
        }
    }

    fn open_folder(&self, folder: &WorkspacePath) -> Option<OwnedFd> {
        let flags = OFlags::DIRECTORY | OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
        folder_of(self, folder)
            .ok()
            .and_then(|(parent, name)| openat(&parent, name.as_str(), flags, Mode::empty()).ok())
    }

    /// The name and the kind of each entry of `folder`; none when it cannot be read.
    fn entries(&self, folder: &WorkspacePath) -> Vec<(String, FileType)> {
        let listed = self
            .open_folder(folder)
            .and_then(|fd| Dir::read_from(fd).ok());
        listed
            .into_iter()
            .flatten()
            .filter_map(Result::ok)
            .filter_map(|entry| {
                Some((
                    entry.file_name().to_str().ok()?.to_owned(),
                    entry.file_type(),
                ))
            })
            .filter(|(name, _)| name != "." && name != "..")
            .collect()
    }

    /// Removes a folder that a change created: true when it is gone, false when it holds files.
    pub(in crate::change) fn remove_folder(&self, folder: &WorkspacePath) -> Result<bool, TargetFault> {
        let Ok((parent, name)) = folder_of(self, folder) else {
            return self.is_absent(folder);
        };
        match unlinkat(&parent, name.as_str(), AtFlags::REMOVEDIR) {
            Ok(()) | Err(Errno::NOENT) => Ok(true),
            Err(Errno::NOTEMPTY | Errno::EXIST) => Ok(false),
            Err(error) => Err(unsafe_open(error)),
        }
    }
}

#[cfg(test)]
#[path = "../../tests/process/internal/empty_tree.rs"]
mod process;
