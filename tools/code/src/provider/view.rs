//! The worktree that a server answers for. A server reads the sources of its home from the disk;
//! for another worktree of the same family it is given the text of each file that differs there.

use std::path::Path;

use code_contract::WorkspacePath;

use super::Provider;
use super::failure::Failure;
use super::failure::failed;
use crate::workspace::{self, Digests};

impl Provider {
    /// The folder that the server was started in, whose paths it speaks of.
    pub(crate) fn home(&self) -> &Path {
        &self.home
    }

    /// Answers for the worktree `root` from now on. `home` and `here` are the Rust sources of the
    /// server's home and of that worktree.
    pub(crate) fn look_at(
        &mut self,
        root: &Path,
        home: &Digests,
        here: &Digests,
        stop: &dyn Fn() -> bool,
    ) -> Result<(), Failure> {
        self.root = root.to_path_buf();
        // A file that is not here is empty: no other file declares it as a module.
        let empty = blake3::hash(b"");
        let stale: Vec<WorkspacePath> = self
            .opened
            .iter()
            .filter(|(file, given)| here.get(*file).unwrap_or(&empty) != *given)
            .map(|(file, _)| file.clone())
            .collect();
        let differing: Vec<&WorkspacePath> = here
            .iter()
            .filter(|(file, digest)| home.get(*file) != Some(*digest))
            .map(|(file, _)| file)
            .chain(home.keys().filter(|file| !here.contains_key(*file)))
            .collect();
        // A stale file is given its text too. The server reads a file that is only closed from the
        // disk again, in its own time, and could answer before that.
        for file in stale.iter().chain(differing) {
            let text = if here.contains_key(file) {
                workspace::text(root, file).map_err(failed)?
            } else {
                String::new()
            };
            self.open(file, &text, stop)?;
        }
        Ok(())
    }
}
