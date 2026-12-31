//! The files that Git ignores and that are still code of the project, such as what a protobuf compiler
//! writes. A server that does not list the uses in such a file would make a used symbol look unused.
//!
//! basedpyright lists a use only in a file that it was given. jdtls leaves out a folder of generated
//! sources that no Maven or Gradle plugin it knows declares. The servers of the other languages load
//! such files themselves.

use std::path::Path;

use ignore::{DirEntry, WalkBuilder};

use super::super::Held;
use super::{Seen, View, see_source};
use crate::provider::Language;
use crate::workspace::is_source;

/// `held`, and the ignored files of the language that are code of the project.
pub(super) fn with_ignored(view: &View, language: Language, mut held: Vec<Held>) -> Vec<Held> {
    if held.is_empty() {
        return held;
    }
    match language {
        Language::Python => with_imported(left_out(view, language, &held, is_python_project), held),
        Language::Java => {
            let generated = left_out(view, language, &held, is_maven_or_gradle_output);
            held.extend(generated);
            held
        }
        _ => held,
    }
}

/// `held`, and each ignored file that one of them may import, or that such a file may.
fn with_imported(mut left: Vec<Held>, mut held: Vec<Held>) -> Vec<Held> {
    let mut unread = 0;
    while unread < held.len() && !left.is_empty() {
        let (imported, others) = left
            .into_iter()
            .partition(|file| may_be_imported(&file.at, held.get(unread..).unwrap_or_default()));
        unread = held.len();
        held.extend::<Vec<_>>(imported);
        left = others;
    }
    held
}

/// Whether a file spells the last part of the module's name. The server decides whether the import
/// is of this module.
fn may_be_imported(path: &Path, held: &[Held]) -> bool {
    let named = path.with_extension("");
    let module = if named.ends_with("__init__") {
        named.parent()
    } else {
        Some(named.as_path())
    };
    module
        .and_then(Path::file_name)
        .and_then(std::ffi::OsStr::to_str)
        .is_some_and(|module| held.iter().any(|file| file.source.text.contains(module)))
}

/// The files of the language that `held` lacks, in the folders that `enters` accepts.
fn left_out(view: &View, language: Language, held: &[Held], enters: fn(&DirEntry) -> bool) -> Vec<Held> {
    let known: std::collections::HashSet<&Path> = held.iter().map(|file| file.at.as_path()).collect();
    WalkBuilder::new(view.root())
        .standard_filters(false)
        .hidden(true)
        .filter_entry(enters)
        .build()
        .flatten()
        .filter(|entry| {
            is_source(entry.path(), language)
                && entry.file_type().is_some_and(|kind| kind.is_file())
                && !known.contains(entry.path())
        })
        .filter_map(|entry| match see_source(view, entry.path()) {
            Ok(Seen::Held(file)) => Some(file),
            _ => None,
        })
        .collect()
}

/// Whether a folder or file is not in installed packages or in copies of the source that a build made.
fn is_python_project(entry: &DirEntry) -> bool {
    let named = entry.file_name().to_str().is_some_and(|name| {
        matches!(
            name,
            "node_modules" | "__pycache__" | "site-packages" | "build" | "dist" | "target"
        )
    });
    !named && !entry.path().join("pyvenv.cfg").exists()
}

/// Whether a folder or file is on the way to generated sources, or in them: Maven writes them to
/// `target/generated-sources` and `target/generated-test-sources`, and Gradle to `build/generated`.
fn is_maven_or_gradle_output(entry: &DirEntry) -> bool {
    let name = entry.file_name().to_str().unwrap_or_default();
    let parent = entry.path().parent().and_then(Path::file_name);
    match parent.and_then(std::ffi::OsStr::to_str) {
        Some("target") => matches!(name, "generated-sources" | "generated-test-sources"),
        Some("build") => name == "generated",
        _ => name != "node_modules",
    }
}
