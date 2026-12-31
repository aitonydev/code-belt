//! The files of one question.
//!
//! `scan` walks the workspace once on several threads, and each thread reads the source files
//! that it finds, once. It keeps the files that hold the name, each with every occurrence of
//! the name, and it names everything that it could not examine. The snapshot of the kept files is taken twice, before
//! the provider is asked and after, so a file that changed in between is seen.
//!
//! Which files: every source file that Git does not ignore, tracked or not, and never
//! `node_modules` or `.git`. The rules are the ignore files of the workspace and of the folders
//! above it, with or without a `.git` folder. The ignore file of the user is not read, so an
//! answer is the same on every machine.

mod capture;
mod corpus;
mod digests;
mod gap;
mod line;
mod link;
mod listing;
mod mentions;
mod occurrence;
mod scan;
mod text;
pub(crate) mod view;
mod walk;
pub(crate) use view::{Source, View};

use std::path::{Component, Path, PathBuf};

use code_contract::{Refusal, WorkspacePath};

use crate::provider::Language;

pub(crate) use capture::{Digests, capture, inputs};
pub(crate) use corpus::{Corpus, Hits};
pub(crate) use digests::{FileState, digest_of};
pub(crate) use line::printed_line;
pub(crate) use link::unread_language;
pub(crate) use listing::entries;
pub(crate) use mentions::{Spelled, mentions};
pub(crate) use occurrence::{Occurrence, code_identifier_at, identifier_bytes, occurrence_at, python_identifier_at};
pub(crate) use scan::{Candidate, Scan, is_source, scan};
pub(crate) use text::{
    admitted_path, examine, may_export_all, missing_file, open_input, project_sql_dialect, read, snapshot, snapshot_name,
    sql_dialect, text,
};
pub(crate) use walk::{Formats, Sources, format_sources, outline_sources, source_texts, sources, style_sources, texts_of};

/// Installed dependencies are outside the workspace even when their paths are under its root.
pub(crate) fn is_in_package(file: &WorkspacePath) -> bool {
    file.as_str().split('/').any(|part| part == "node_modules")
}

/// Cargo and Fallow report relative names containing dot segments. Fold those
/// for comparison only. File reads still go through physical path admission.
pub(crate) fn reported_path(path: &Path) -> Option<WorkspacePath> {
    let mut relative = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Normal(part) => relative.push(part),
            Component::CurDir => {}
            Component::ParentDir if relative.pop() => {}
            _ => return None,
        }
    }
    WorkspacePath::parse(relative.to_str()?).ok()
}

/// The language of a source file of the workspace, or the refusal that names a file that no
/// provider reads.
pub(crate) fn source_language(file: &WorkspacePath) -> Result<Language, Refusal> {
    Language::of(Path::new(file.as_str())).ok_or_else(|| Refusal::NoProviderForFile { file: file.clone() })
}

/// The text of the file that a question targets, or the refusal that says why it cannot be read.
pub(crate) fn target_text(root: &Path, file: &WorkspacePath) -> Result<String, Refusal> {
    text(root, file).map_err(|reason| Refusal::TargetFileNotRead { file: file.clone(), reason })
}

pub(crate) fn require_identifier(
    file: &WorkspacePath,
    at: code_contract::Position,
    found: Result<Option<Occurrence>, String>,
) -> Result<Occurrence, Refusal> {
    found
        .map_err(|reason| Refusal::TargetFileNotRead { file: file.clone(), reason })?
        .ok_or_else(|| Refusal::NoIdentifierAt { file: file.clone(), at })
}

#[cfg(test)]
#[path = "workspace/tests.rs"]
mod tests;

#[cfg(test)]
#[path = "../tests/process/internal/workspace.rs"]
mod process;
