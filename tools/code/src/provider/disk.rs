//! The disk as a language server was last told of it. A server that Code Belt keeps does not look at
//! the disk by itself: `tsrs` answers from the first text that it read of a file until it is told
//! that the file changed.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use code_contract::WorkspacePath;
use lsp_types::notification::DidChangeWatchedFiles;
use lsp_types::{DidChangeWatchedFilesParams, FileChangeType, FileEvent};
use rayon::prelude::*;

use super::Provider;
use super::profile::{Profile, Readiness};
use crate::workspace::{self, FileState, digest_of};

pub(super) struct Disk {
    files: BTreeMap<WorkspacePath, Told>,
    /// The folders of installed packages beside each manifest. An install replaces what they hold.
    packages: Vec<(PathBuf, FileState)>,
}

/// A file as the server was told of it. The state of the file is enough, so a question reads no
/// bytes and the size of the workspace has no limit.
struct Told {
    state: FileState,
    /// Of a file that changed a moment ago: the next write could leave it the same state.
    digest: Option<blake3::Hash>,
}

impl Told {
    fn of(path: &Path, now: Option<i64>) -> Option<Self> {
        let state = FileState::at(path)?;
        let settled = now.is_some_and(|now| state.is_settled(now));
        let digest = if settled { None } else { digest_of(path) };
        Some(Self { state, digest })
    }

    fn is_still(&self, now: &Self, path: &Path) -> bool {
        self.digest.map_or_else(
            || self.state == now.state,
            |digest| now.digest.or_else(|| digest_of(path)) == Some(digest),
        )
    }
}

/// The files that changed, each with what happened to it.
type Changes = Vec<(WorkspacePath, FileChangeType)>;

impl Disk {
    /// `None` for rust-analyzer, which is shown each changed file as an open document.
    pub(super) fn of(root: &Path, profile: &Profile) -> Option<Self> {
        if profile.readiness == Readiness::Quiescent {
            return None;
        }
        let now = ait_process::clock::wall_clock().map(|(now, _)| now.unix_seconds());
        let files = workspace::inputs(root)
            .into_par_iter()
            .filter_map(|file| {
                let told = Told::of(&root.join(file.as_str()), now)?;
                Some((file, told))
            })
            .collect();
        let packages = packages(root, &files);
        Some(Self { files, packages })
    }

    /// The files of `root` that differ from `before`. `None`: other packages are installed, and a
    /// server reads those once.
    pub(super) fn changes_since(&self, before: &Self, root: &Path) -> Option<Changes> {
        if self.packages != before.packages {
            return None;
        }
        let written = self.files.iter().filter_map(|(file, told)| {
            let kind = match before.files.get(file) {
                Some(known) if known.is_still(told, &root.join(file.as_str())) => return None,
                Some(_) => FileChangeType::CHANGED,
                None => FileChangeType::CREATED,
            };
            Some((file.clone(), kind))
        });
        let deleted = before
            .files
            .keys()
            .filter(|file| !self.files.contains_key(*file))
            .map(|file| (file.clone(), FileChangeType::DELETED));
        Some(written.chain(deleted).collect())
    }
}

fn packages(root: &Path, files: &BTreeMap<WorkspacePath, Told>) -> Vec<(PathBuf, FileState)> {
    let manifests = files.keys().filter_map(|file| {
        Path::new(file.as_str())
            .parent()
            .filter(|_| file.as_str().ends_with("package.json"))
    });
    let mut folders = Vec::new();
    for installed in manifests.map(|package| root.join(package).join("node_modules")) {
        // The packages of one publisher share a folder.
        let shared = std::fs::read_dir(&installed)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|entry| entry.file_name().as_encoded_bytes().starts_with(b"@"))
            .map(|entry| entry.path());
        folders.extend(shared);
        folders.push(installed);
    }
    folders.sort();
    folders
        .into_iter()
        .filter_map(|folder| {
            let state = FileState::at(&folder)?;
            Some((folder, state))
        })
        .collect()
}

impl Provider {
    /// Tells the server which files changed on the disk.
    pub(super) fn tell(&mut self, changes: Changes) -> Result<(), String> {
        if changes.is_empty() {
            return Ok(());
        }
        let changes = changes
            .into_iter()
            .map(|(file, kind)| {
                let uri = self.uri(&file).map_err(|_| format!("{file} has no URI"))?;
                Ok(FileEvent::new(uri, kind))
            })
            .collect::<Result<_, String>>()?;
        self.session
            .notify::<DidChangeWatchedFiles>(DidChangeWatchedFilesParams { changes })
    }
}

#[cfg(test)]
#[path = "../../tests/process/internal/disk.rs"]
mod process;
