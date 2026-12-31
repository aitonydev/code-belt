//! The folder whose `Cargo.toml` a workspace is built from.

use std::path::{Path, PathBuf};

/// The workspace root when it holds a manifest, or the one folder directly below it that does, as
/// `src-tauri` of a Tauri application. rust-analyzer finds a project by the same two places.
/// Several such folders are separate projects, and none of them speaks for the workspace.
pub(crate) fn cargo_folder(root: &Path) -> Result<PathBuf, String> {
    let holds_manifest = |folder: &Path| folder.join("Cargo.toml").is_file();
    if holds_manifest(root) {
        return Ok(root.to_path_buf());
    }
    let mut below: Vec<PathBuf> = std::fs::read_dir(root)
        .map_err(|error| format!("the workspace root could not be listed: {error}"))?
        .filter_map(|entry| Some(entry.ok()?.path()))
        .filter(|folder| holds_manifest(folder))
        .collect();
    below.sort();
    match below.as_slice() {
        [] => Err("the workspace root and the folders directly below it hold no Cargo.toml".to_owned()),
        [one] => Ok(one.clone()),
        several => Err(format!(
            "the workspace root holds no Cargo.toml and {} folders below it do ({}); ask with --workspace set to one of them",
            several.len(),
            several
                .iter()
                .filter_map(|folder| folder.file_name()?.to_str())
                .collect::<Vec<_>>()
                .join(", ")
        )),
    }
}

#[cfg(test)]
#[path = "../../tests/process/internal/cargo_folder.rs"]
mod process;
