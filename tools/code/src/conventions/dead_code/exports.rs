//! The disk read of the package that owns a file: the nearest `package.json` above it, read and parsed.
//! What the manifest means for the file is `answer`'s rule.

use std::path::{Path, PathBuf};

use code_contract::WorkspacePath;
use serde_json::Value;

use crate::answer::{Owner, owner};

/// The owner of a file, read from the disk. `None` when the nearest `package.json` cannot be read or
/// parsed, so Code Belt does not know who owns the file.
pub(crate) fn owner_of(root: &Path, file: &WorkspacePath) -> Option<Owner> {
    let Some((folder, manifest)) = nearest_manifest(root, file) else {
        return Some(Owner::Standalone);
    };
    let text = std::fs::read_to_string(manifest).ok()?;
    let manifest: Value = serde_json::from_str(&text).ok()?;
    Some(owner(&folder, file.as_str(), &manifest))
}

/// The folder and the path of the nearest `package.json` above a file. The folders are tried from the
/// file's own folder outwards, and the workspace root last.
fn nearest_manifest(root: &Path, file: &WorkspacePath) -> Option<(String, PathBuf)> {
    let text = file.as_str();
    text.match_indices('/')
        .map(|(index, _)| &text[..index])
        .rev()
        .chain(std::iter::once(""))
        .find_map(|folder| {
            let manifest = root.join(folder).join("package.json");
            manifest.is_file().then(|| (folder.to_owned(), manifest))
        })
}
