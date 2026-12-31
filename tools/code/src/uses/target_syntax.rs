//! What the syntax of the target file gives to a question, read by the grammar of its language.
use crate::provider::Language;
use crate::shown::PlaceFacts;
use crate::syntax::outline::{self, Outline};
use crate::syntax::rust;
use crate::syntax::usage::{self, Identifier};
use code_contract::{Refusal, WorkspacePath};
use std::path::Path;

/// What the syntax of the target file gives to a question: the outline whose extents bound the
/// population, the identifiers, and the facts of each place.
pub(super) struct Syntax {
    pub(super) outline: Outline,
    pub(super) identifiers: Vec<Identifier>,
    pub(super) facts: PlaceFacts,
}

/// A TypeScript file, read by Oxc, or a Python, Go, Java or Ruby file, read by its grammar.
pub(super) fn source_syntax(file: &WorkspacePath, text: &str) -> Result<Syntax, Refusal> {
    let not_parsed = || Refusal::TargetFileNotRead { file: file.clone(), reason: "the source could not be parsed".to_owned() };
    let identifiers = match Language::of(Path::new(file.as_str())) {
        Some(Language::TypeScript) => usage::identifiers(text, file),
        _ => crate::syntax::tagged_identifiers(text, file),
    };
    Ok(Syntax {
        outline: outline::outline(text, file).ok_or_else(not_parsed)?,
        identifiers: identifiers.ok_or_else(not_parsed)?,
        facts: PlaceFacts::read(file, text).ok_or_else(not_parsed)?,
    })
}

pub(super) fn rust_syntax(file: &WorkspacePath, text: &str) -> Result<Syntax, Refusal> {
    let not_parsed = || Refusal::TargetFileNotRead { file: file.clone(), reason: "the source could not be parsed".to_owned() };
    let outline = outline::outline(text, file).ok_or_else(not_parsed)?;
    let parsed = rust::read(text).ok_or_else(not_parsed)?;
    Ok(Syntax { facts: PlaceFacts::new(file, text, &outline, parsed.usages), identifiers: parsed.identifiers, outline })
}
