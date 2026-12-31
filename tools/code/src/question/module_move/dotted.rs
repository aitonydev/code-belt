//! A Python module and a Java type are also named by a dotted path in text that no import holds: a
//! Django setting, `include("shop.urls")`, a `mock.patch` target, a Spring XML file,
//! `Class.forName`. The language server repairs imports, not those, so each one the edits leave
//! behind is a place the move does not account for.

use std::collections::{BTreeMap, BTreeSet};
use std::num::NonZeroU32;
use std::path::Path;

use code_contract::{ChangeGap, Gap, Position, WorkspacePath};

use crate::provider::Replacement;
use crate::workspace::Candidate;

const REASON: &str = "this text names the moved file by its dotted path, which the language server does not repair";

/// The places that still name `from` by `<folder>.<module>` after the edits: in the read
/// candidates on a line no edit touches, and anywhere in an unread file. A module of a
/// `templatetags` folder is also loaded by its bare name, so every unread file that spells it is
/// one, and so is an unread file that `read` cannot give. A module at the root has no dotted name
/// to look for.
pub(super) fn left(
    read: &dyn Fn(&WorkspacePath) -> Option<String>,
    from: &WorkspacePath,
    candidates: &BTreeMap<WorkspacePath, Candidate>,
    edits: &BTreeMap<WorkspacePath, Vec<Replacement>>,
    unread: &[Gap],
) -> Vec<ChangeGap> {
    let path = Path::new(from.as_str());
    let (Some(folder), Some(stem)) = (
        path.parent()
            .and_then(Path::file_name)
            .and_then(|name| name.to_str()),
        path.file_stem().and_then(|stem| stem.to_str()),
    ) else {
        return Vec::new();
    };
    let dotted = format!("{folder}.{stem}");
    let named = candidates.iter().filter_map(|(file, candidate)| {
        // An edit can span lines: jdtls rewrites the whole group of imports.
        let edited: BTreeSet<u32> = edits
            .get(file)
            .into_iter()
            .flatten()
            .flat_map(|edit| edit.span.start().line.get()..=edit.span.end().line.get())
            .collect();
        // A comment or docstring that names the module goes stale; it breaks nothing.
        let prose = crate::syntax::prose(&candidate.text, file).unwrap_or_default();
        let at: Vec<Position> = places(&candidate.text, &dotted)
            .filter(|(byte, place)| !edited.contains(&place.line.get()) && !prose.iter().any(|range| range.contains(byte)))
            .map(|(_, place)| place)
            .collect();
        gap(file, at)
    });
    let unread = unread.iter().filter_map(|gap| {
        let Gap::UnreadLanguage { file, .. } = gap else {
            return Some(ChangeGap::Search { gap: gap.clone() });
        };
        match read(file).filter(|_| folder != "templatetags") {
            Some(text) => self::gap(
                file,
                places(&text, &dotted).map(|(_, place)| place).collect(),
            ),
            None => Some(ChangeGap::Search { gap: gap.clone() }),
        }
    });
    named.chain(unread).collect()
}

fn gap(file: &WorkspacePath, at: Vec<Position>) -> Option<ChangeGap> {
    (!at.is_empty()).then(|| ChangeGap::Search { gap: crate::answer::no_verdict(file.clone(), at, REASON.to_owned()) })
}

/// Where `dotted` stands as a whole name in `text`, by byte and place: not inside a longer
/// identifier.
fn places<'t>(text: &'t str, dotted: &'t str) -> impl Iterator<Item = (usize, Position)> + 't {
    let word = |c: char| c.is_alphanumeric() || c == '_';
    text.match_indices(dotted).filter_map(move |(at, _)| {
        let before = text[..at].chars().next_back().is_some_and(word);
        let after = text[at + dotted.len()..].chars().next().is_some_and(word);
        let line_start = text[..at].rfind('\n').map_or(0, |end| end + 1);
        let line = u32::try_from(text[..at].matches('\n').count() + 1).ok()?;
        let column = u32::try_from(text[line_start..at].chars().count() + 1).ok()?;
        (!before && !after).then_some((
            at,
            Position { line: NonZeroU32::new(line)?, column: NonZeroU32::new(column)? },
        ))
    })
}

/// The bytes where `dotted` stands as the start of a dotted name: `a.b` in `a.b.c`, and not in
/// `x.a.b` or `a.bc`.
pub(in crate::question) fn whole<'t>(text: &'t str, dotted: &'t str) -> impl Iterator<Item = usize> + 't {
    places(text, dotted)
        .map(|(at, _)| at)
        .filter(|at| !text[..*at].ends_with('.'))
}

#[cfg(test)]
#[path = "dotted_tests.rs"]
mod tests;
