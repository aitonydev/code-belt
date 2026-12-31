//! The facts that the index derives from a file's text, and the digests that name them.

use std::collections::BTreeMap;
use std::path::Path;

use code_contract::{FileOutline, Gap, LanguageName, WorkspacePath};

#[cfg(test)]
use super::rows::Basis;
use super::rows::FileRow;
use crate::shown::Text;
use crate::syntax::{
    self,
    formats::{Format, ParseFailure},
};

/// The digest of a file's text: the lowercase hexadecimal BLAKE3 hash of its bytes.
pub(crate) fn digest(text: &str) -> String {
    blake3::hash(text.as_bytes()).to_hex().to_string()
}

pub(super) fn changed_rows<'a>(
    sources: &'a BTreeMap<WorkspacePath, String>,
    stored: &'a BTreeMap<String, String>,
) -> impl Iterator<Item = FileRow> + 'a {
    sources.iter().filter_map(move |(path, text)| {
        let digest = digest(text);
        (stored.get(path.as_str()) != Some(&digest)).then(|| FileRow {
            path: path.clone(),
            digest,
            outline: outline_of(path, text).ok(),
        })
    })
}

/// Derives the file outline with the parser of its language.
pub(crate) fn outline_of(file: &WorkspacePath, text: &str) -> Result<FileOutline, Gap> {
    let path = Path::new(file.as_str());
    let language = syntax::language::of(path).ok_or_else(|| Gap::UnreadLanguage {
        file: file.clone(),
        language: path
            .extension()
            .and_then(|part| part.to_str())
            .unwrap_or_default()
            .to_owned(),
    })?;
    let parsed = match language {
        LanguageName::TypeScript | LanguageName::JavaScript => syntax::outline::outline(text, file).ok_or(ParseFailure::Syntax),
        language => syntax::outline_of(language, text),
    };
    let outline = parsed.map_err(|failure| match Format::from_language(language) {
        Some(format) => crate::format_queries::parse_gap(format, file, failure),
        None => Gap::UnparsedFile { file: file.clone(), origin: syntax::origin_for(file) },
    })?;
    Text::new(file, text)
        .file_outline(&outline)
        .map_err(|reason| Gap::UnreadableFile { file: file.clone(), reason })
}

/// The name of the state that a set of files rests on: a digest over the path and digest of each
/// file, in the order of path. Two facts with one snapshot rest on the same bytes.
#[cfg(test)]
pub(crate) fn snapshot_of(basis: &[Basis]) -> String {
    let mut hasher = blake3::Hasher::new();
    let mut ordered: Vec<&Basis> = basis.iter().collect();
    ordered.sort_by(|left, right| left.file.cmp(&right.file));
    for entry in ordered {
        hasher.update(entry.file.as_str().as_bytes());
        hasher.update(b"\0");
        hasher.update(entry.digest.as_bytes());
        hasher.update(b"\0");
    }
    hasher.finalize().to_hex().to_string()
}
