//! Places of a workspace that exist only while another program plans a change: a program that judges
//! a path or a name by what is on disk sees it as it will be.

use std::path::Path;

use code_contract::{ChangeRefusal, Refusal, WorkspacePath};

use super::owner::{root_refusal, target_refusal};
use super::target::{Replace, Root};

/// The folders and the empty files that were not there, made for a while. Each is removed again
/// when this ends, while it is empty.
pub(crate) struct BriefPlaces {
    root: Root,
    folders: Vec<WorkspacePath>,
    files: Vec<WorkspacePath>,
}

impl BriefPlaces {
    /// The folders on the path of `file`, for a language server that moves a file only into a folder
    /// it can see.
    pub(crate) fn folders_for(workspace: &Path, file: &WorkspacePath) -> Result<Self, Refusal> {
        let mut places = Self::none(workspace)?;
        places.make_folders_of(file)?;
        Ok(places)
    }

    /// An empty file at each of `files` that is not there, for a tool that takes a module for the
    /// project's own only when it finds it on disk.
    pub(crate) fn files_at<'a>(workspace: &Path, files: impl IntoIterator<Item = &'a WorkspacePath>) -> Result<Self, Refusal> {
        let mut places = Self::none(workspace)?;
        files
            .into_iter()
            .try_for_each(|file| places.make_file(file))?;
        Ok(places)
    }

    fn none(workspace: &Path) -> Result<Self, Refusal> {
        let root = Root::open(workspace).map_err(root_refusal)?;
        Ok(Self { root, folders: Vec::new(), files: Vec::new() })
    }

    fn make_folders_of(&mut self, file: &WorkspacePath) -> Result<(), Refusal> {
        let missing = self
            .root
            .missing_folders(file)
            .map_err(|fault| target_refusal(file, fault))?;
        // Noted first, so that a folder made before one that fails is removed too.
        self.folders.extend(missing.iter().cloned());
        self.root
            .make_folders(&missing)
            .map_err(|(folder, _)| unmade(folder))
    }

    fn make_file(&mut self, file: &WorkspacePath) -> Result<(), Refusal> {
        self.make_folders_of(file)?;
        let staging = format!(".code-brief-{}.tmp", std::process::id());
        match self.root.create(file, &[], 0o644, &staging) {
            Ok(()) => self.files.push(file.clone()),
            // A file that is there already shows the tool what it needs, and is not this one's.
            Err(Replace::Changed) => {}
            Err(_) => return Err(unmade(file.clone())),
        }
        Ok(())
    }
}

fn unmade(file: WorkspacePath) -> Refusal {
    let reason = "the place of a new file could not be made".to_owned();
    super::refused(ChangeRefusal::UnsafeTarget { reason, file })
}

impl Drop for BriefPlaces {
    fn drop(&mut self) {
        let empty = [blake3::hash(&[])];
        for file in &self.files {
            let name = file.as_str().rsplit('/').next().unwrap_or_default();
            // A file that someone wrote into meanwhile holds other bytes, and stays.
            let _ = self.root.unlink_staged(file, name, &empty);
        }
        for folder in self.folders.iter().rev() {
            let _ = self.root.remove_folder(folder);
        }
    }
}

#[cfg(test)]
#[path = "../../tests/process/internal/brief_folders.rs"]
mod process;
