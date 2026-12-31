//! Admission of the new name of a rename: one identifier of the language, and no edited file that
//! already spells it in code, where it could join two symbols.

use std::collections::BTreeMap;
use std::path::Path;

use code_contract::{ChangeRefusal, ProviderStage, Refusal, SymbolName, WorkspacePath};

use super::refused;
use crate::provider::{Language, OtherMembers, Replacement};
use crate::workspace::{self, Candidate};

/// Whether a new name is one identifier: a letter or `_` first, then letters, digits and `_`.
pub(crate) fn is_identifier(name: &str, language: Language) -> bool {
    if language == Language::TypeScript {
        return oxc::syntax::identifier::is_identifier_name(name);
    }
    let mut characters = name.chars();
    characters
        .next()
        .is_some_and(|first| first == '_' || first.is_alphabetic())
        && characters.all(|character| character == '_' || character.is_alphanumeric())
}

/// Whether the name at these bytes reads a member of a value, as `stack.push` does. It is found
/// through that value, so it never becomes the name of a symbol that no type holds. A member that
/// is written (`exports.push = …`) may declare such a symbol.
fn reads_a_member(text: &str, (start, end): (usize, usize)) -> bool {
    let before = text[..start].trim_end();
    let after = text[end..].trim_start();
    let is_written = after.starts_with('=') && !after.starts_with("==") && !after.starts_with("=>");
    before.ends_with('.') && !before.ends_with("..") && !is_written
}

/// The edited files, each with every occurrence of the new name.
pub(crate) fn spelled(
    root: &Path,
    new_name: &str,
    edits: &BTreeMap<WorkspacePath, Vec<Replacement>>,
) -> Result<Vec<(WorkspacePath, Candidate)>, Refusal> {
    edits
        .keys()
        .map(|file| {
            workspace::read(root, file, new_name)
                .map(|read| (file.clone(), read))
                .map_err(|reason| Refusal::TargetFileNotRead { file: file.clone(), reason })
        })
        .collect()
}

/// Refuses the rename when an edited file already spells the new name in code, where the place
/// could become the same name as the renamed symbol. `others` are places that cannot.
pub(crate) fn refuse_a_taken_name(
    root: &Path,
    symbol: &SymbolName,
    new_name: &str,
    edits: &BTreeMap<WorkspacePath, Vec<Replacement>>,
    others: &OtherMembers,
) -> Result<(), Refusal> {
    let is_member = symbol.parts().len() > 1;
    let mut places = Vec::new();
    for (file, read) in &spelled(root, new_name, edits)? {
        for occurrence in read.occurrences.iter().filter(|at| {
            at.is_code
                && (is_member || !reads_a_member(&read.text, (at.start_byte, at.end_byte)))
                && !others.contains(&(file.clone(), at.start_byte))
        }) {
            places.push(
                occurrence
                    .span(file)
                    .map_err(|detail| Refusal::ProviderFailed { stage: ProviderStage::Answer, detail })?,
            );
        }
    }
    if places.is_empty() {
        return Ok(());
    }
    let name = new_name.to_owned();
    Err(refused(ChangeRefusal::NameTaken { name, at: places }))
}

#[cfg(test)]
#[path = "name_tests.rs"]
mod tests;
