//! The gaps of a walk: a place that the walker could not enter, and a file that is not read.

use std::path::Path;

use code_contract::{Gap, Refusal, WorkspacePath};

use crate::provider::Language;

use super::scan::is_source;

/// Why a file that is not a regular file is not read.
pub(super) const NOT_REGULAR: &str = "the file is not a regular file, so it is not read";

/// The gap for a place that the walk could not enter. The walk reads folders and not files, so
/// a path that is no source file stands for a folder with an unknown number of files.
pub(super) fn not_walked(root: &Path, language: Language, error: &ignore::Error) -> Result<Gap, Refusal> {
    walk_gap(root, error, |path| is_source(path, language))
}

pub(super) fn walk_gap(root: &Path, error: &ignore::Error, source: impl Fn(&Path) -> bool) -> Result<Gap, Refusal> {
    // The walker puts the words of the operating system in a sentence of its own that holds
    // the absolute path. The cause inside that sentence is what the system said.
    let reason = error.io_error().map_or_else(
        || error.to_string(),
        |wrapped| std::error::Error::source(wrapped).map_or_else(|| wrapped.to_string(), ToString::to_string),
    );
    let file = error_path(error)
        .and_then(|path| path.strip_prefix(root).ok())
        .and_then(Path::to_str)
        .and_then(|relative| WorkspacePath::parse(relative).ok());
    let (Some(path), Some(file)) = (error_path(error), file) else {
        return Err(Refusal::WorkspaceNotRead { reason });
    };
    Ok(if source(path) && !path.is_dir() {
        Gap::UnreadableFile { file, reason }
    } else {
        Gap::UnreadableFolder { folder: file, reason }
    })
}

fn error_path(error: &ignore::Error) -> Option<&Path> {
    match error {
        ignore::Error::Partial(errors) => errors.iter().find_map(error_path),
        ignore::Error::WithPath { path, .. } => Some(path),
        ignore::Error::WithLineNumber { err, .. } | ignore::Error::WithDepth { err, .. } => error_path(err),
        ignore::Error::Loop { child, .. } => Some(child),
        _ => None,
    }
}
