//! Which TypeScript project config governs a file.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use code_contract::WorkspacePath;

/// The names of the configs that state a project's options for the files of their folder.
const CONFIGS: [&str; 2] = ["tsconfig.json", "jsconfig.json"];

/// The folders that were looked at, each with the nearest folder, itself or above it inside the
/// workspace, that holds a config.
#[derive(Default)]
pub(crate) struct Folders(HashMap<PathBuf, Option<PathBuf>>);

impl Folders {
    /// The folder of the config that governs `file`.
    pub(crate) fn project(&mut self, root: &Path, file: &WorkspacePath) -> Option<PathBuf> {
        let folder = Path::new(file.as_str())
            .parent()
            .unwrap_or_else(|| Path::new(""));
        self.nearest(root, folder)
    }

    fn nearest(&mut self, root: &Path, folder: &Path) -> Option<PathBuf> {
        if let Some(known) = self.0.get(folder) {
            return known.clone();
        }
        let at = root.join(folder);
        let project = if CONFIGS.iter().any(|config| at.join(config).is_file()) {
            Some(folder.to_path_buf())
        } else {
            folder.parent().and_then(|above| self.nearest(root, above))
        };
        self.0.insert(folder.to_path_buf(), project.clone());
        project
    }
}
