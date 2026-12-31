//! The file paths of the workspace and the URIs of the language server, in both directions.

use std::path::{Path, PathBuf};
use std::str::FromStr;

use code_contract::WorkspacePath;
use lsp_types::Uri;
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};

use super::Provider;
use super::failure::{Failure, failed};
use crate::session::file_uri_path;

/// The characters of a path that stand in a URI as they are. Every other byte is `%XX`.
const AS_IT_IS: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'/')
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'~');

pub(super) fn uri_of(path: &Path) -> Option<Uri> {
    let encoded = utf8_percent_encode(path.to_str()?, AS_IT_IS);
    Uri::from_str(&format!("file://{encoded}")).ok()
}

/// The path that a URI names, as text, for a file outside the workspace. The URI itself when it
/// names no path.
pub(super) fn outside_path(uri: &Uri) -> String {
    path_of(uri).map_or_else(
        || uri.as_str().to_owned(),
        |path| path.to_string_lossy().into_owned(),
    )
}

fn path_of(uri: &Uri) -> Option<PathBuf> {
    file_uri_path(uri)
}

pub(super) fn file_in(root: &Path, uri: &Uri) -> Result<WorkspacePath, Failure> {
    path_of(uri)
        .as_deref()
        .and_then(|path| path.strip_prefix(root).ok())
        .and_then(Path::to_str)
        .and_then(|relative| WorkspacePath::parse(relative).ok())
        .ok_or_else(|| {
            failed(format!(
                "the provider named a place outside the workspace: {}",
                uri.as_str()
            ))
        })
}

/// Whether a URI names a file outside the workspace at `root`: code that Code Belt does not read, such
/// as a library or a stub of the standard library. jdtls names a class of a library by the URI of its
/// class file. Any other URI that names no file is not outside.
pub(super) fn outside(root: &Path, uri: &Uri) -> bool {
    path_of(uri).map_or_else(
        || uri.as_str().starts_with("jdt://contents/"),
        |path| !path.starts_with(root),
    )
}

/// Whether a URI names a file that a Cargo build script wrote: one below `build/<package>/…/out` of a
/// build folder.
pub(super) fn is_build_output(uri: &Uri) -> bool {
    path_of(uri).is_some_and(|path| {
        let mut parts = path.components().map(std::path::Component::as_os_str);
        parts.any(|part| part == "build") && parts.skip(1).any(|part| part == "out")
    })
}

impl Provider {
    pub(super) fn uri(&self, file: &WorkspacePath) -> Result<Uri, Failure> {
        uri_of(&self.home.join(file.as_str())).ok_or_else(|| failed(format!("{file} has no URI")))
    }

    /// The file of the workspace that a URI of the provider names. A URI outside the workspace is
    /// named by its path, which the provider gave and Code Belt does not read.
    pub(super) fn file_of(&self, uri: &Uri) -> Result<WorkspacePath, Failure> {
        file_in(&self.home, uri)
    }
}

#[cfg(test)]
#[path = "uri_tests.rs"]
mod tests;
