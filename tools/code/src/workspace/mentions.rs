//! The places that a rename leaves: every whole word of the old name that no compiler answers for.

use std::collections::BTreeMap;
use std::num::NonZeroU32;
use std::path::Path;

use code_contract::{MentioningFile, Mentions, Position, WorkspacePath};
use rayon::prelude::*;

use super::corpus::word_starts;
use super::scan::Candidate;
use super::walk::named;
use super::{entries, text};
use crate::provider::Language;

/// The most lines that are listed. A name that more lines spell is a common word, whose places say
/// nothing about the symbol.
const LISTED: usize = 200;

/// The name that a rename replaces, in the source of its language.
#[derive(Clone, Copy)]
pub(crate) struct Spelled<'a> {
    pub(crate) name: &'a str,
    pub(crate) language: Language,
}

/// The mentions of a name, by file. In a file of its language they are the words outside code, since
/// each one in code is an edit or another symbol. In any other file they are all its words. A
/// file that cannot be read as text has none.
pub(crate) fn mentions(
    root: &Path,
    spelled: Spelled<'_>,
    candidates: &BTreeMap<WorkspacePath, Candidate>,
    is_edited: impl Fn(&WorkspacePath, Position) -> bool + Sync,
) -> Option<Mentions> {
    let entries = entries(root);
    let found = entries.par_iter().filter_map(|entry| {
        let entry = entry
            .as_ref()
            .ok()
            .filter(|entry| entry.file_type().is_some_and(|kind| kind.is_file()))?;
        let file = named(root, entry.path()).ok()?;
        let keep = |at| !is_edited(&file, at);
        let lines = if Language::of(entry.path()) == Some(spelled.language) {
            let places = candidates
                .get(&file)?
                .occurrences
                .iter()
                .filter(|at| !at.is_code)
                .map(|at| at.position);
            remaining(places, keep)
        } else {
            let source = text(root, &file).ok()?;
            remaining(words(&source, spelled.name), keep)
        };
        (!lines.is_empty()).then_some(MentioningFile { file, lines })
    });
    let mut files: Vec<MentioningFile> = found.collect();
    files.sort_by(|left, right| left.file.cmp(&right.file));
    let lines: usize = files.iter().map(|held| held.lines.len()).sum();
    if lines > LISTED {
        let lines = NonZeroU32::new(u32::try_from(lines).ok()?)?;
        return Some(Mentions::Counted { lines });
    }
    (!files.is_empty()).then_some(Mentions::Listed { files })
}

fn remaining(places: impl Iterator<Item = Position>, keep: impl Fn(Position) -> bool) -> Vec<NonZeroU32> {
    let mut lines = Vec::new();
    for at in places {
        if lines.last() != Some(&at.line) && keep(at) {
            lines.push(at.line);
        }
    }
    lines
}

/// Only edited spans need columns. Count characters between matches once,
/// including on long lines, without constructing or redacting source excerpts.
fn words<'a>(text: &'a str, name: &'a str) -> impl Iterator<Item = Position> + 'a {
    let one_based = |value| u32::try_from(value).ok().and_then(NonZeroU32::new);
    let (mut line, mut column, mut cursor) = (1usize, 1usize, 0);
    word_starts(text, name).filter_map(move |at| {
        let between = &text[cursor..at];
        cursor = at;
        if let Some(end) = between.rfind('\n') {
            line += between.matches('\n').count();
            column = between[end + 1..].chars().count() + 1;
        } else {
            column += between.chars().count();
        }
        Some(Position { line: one_based(line)?, column: one_based(column)? })
    })
}

#[cfg(test)]
#[path = "../../tests/process/internal/mentions.rs"]
mod process;
