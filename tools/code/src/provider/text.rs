//! The geometry of the text that Code Belt read: the line, the UTF-16 unit, the byte and the column of
//! each place, and the span of a range that the provider names.

use std::collections::HashMap;
use std::num::NonZeroU32;

use code_contract::{EditRange, Position, Span, WorkspacePath};
use lsp_types::Range;

/// A text with the byte where each of its lines starts, so a line is found without a new pass.
pub(super) struct Lines<'t> {
    pub(super) text: &'t str,
    starts: Vec<usize>,
}

impl<'t> Lines<'t> {
    pub(super) fn of(text: &'t str) -> Self {
        let after_each_newline = text.match_indices('\n').map(|(newline, _)| newline + 1);
        Self { text, starts: std::iter::once(0).chain(after_each_newline).collect() }
    }

    /// The byte where a line starts and its text without its ending. Lines count from 0.
    pub(super) fn line(&self, number: u32) -> Option<(usize, &'t str)> {
        let index = usize::try_from(number).ok()?;
        let start = *self.starts.get(index)?;
        let end = self
            .starts
            .get(index + 1)
            .map_or(self.text.len(), |next| next - 1);
        Some((start, self.text.get(start..end)?.trim_end_matches('\r')))
    }

    pub(super) const fn line_count(&self) -> usize {
        self.starts.len()
    }
}

pub(super) fn position_at(lines: &Lines<'_>, at: Position) -> Option<lsp_types::Position> {
    let line = at.line.get().checked_sub(1)?;
    let (_, text) = lines.line(line)?;
    let wanted = usize::try_from(at.column.get().checked_sub(1)?).ok()?;
    let prefix: String = text.chars().take(wanted).collect();
    if prefix.chars().count() != wanted {
        return None;
    }
    Some(lsp_types::Position { line, character: u32::try_from(prefix.encode_utf16().count()).ok()? })
}

/// The byte and the column of each UTF-16 unit of a line, in one pass over the line. The units
/// are in rising order and count from 0; a column counts characters from 1. `None`: a unit is
/// inside a character or after the end of the line.
pub(super) fn columns_at(line: &str, units: &[u32]) -> Option<HashMap<u32, (usize, u32)>> {
    let mut places = HashMap::with_capacity(units.len());
    let mut wanted = units.iter().copied().peekable();
    let (mut unit, mut column) = (0u32, 1u32);
    for (byte, character) in line.char_indices() {
        if wanted.next_if_eq(&unit).is_some() {
            places.insert(unit, (byte, column));
        }
        unit += u32::try_from(character.len_utf16()).ok()?;
        column += 1;
        if wanted.peek().is_some_and(|next| *next < unit) {
            return None;
        }
    }
    if wanted.next_if_eq(&unit).is_some() {
        places.insert(unit, (line.len(), column));
    }
    wanted.peek().is_none().then_some(places)
}

/// The span of a range of the provider in a file whose text Code Belt holds.
pub(super) fn span_of(file: &WorkspacePath, lines: &Lines<'_>, range: Range) -> Option<Span> {
    Span::new(
        file.clone(),
        position(lines, range.start)?,
        position(lines, range.end)?,
    )
    .ok()
}

pub(super) fn edit_range_of(file: &WorkspacePath, lines: &Lines<'_>, range: Range) -> Option<EditRange> {
    EditRange::new(
        file.clone(),
        position(lines, range.start)?,
        position(lines, range.end)?,
    )
    .ok()
}

fn position(lines: &Lines<'_>, at: lsp_types::Position) -> Option<Position> {
    let (_, column) = coordinates(lines, at)?;
    Some(Position { line: NonZeroU32::new(at.line.checked_add(1)?)?, column: NonZeroU32::new(column)? })
}

pub(super) fn byte_range(lines: &Lines<'_>, range: Range) -> Option<std::ops::Range<usize>> {
    Some(coordinates(lines, range.start)?.0..coordinates(lines, range.end)?.0)
}

fn coordinates(lines: &Lines<'_>, at: lsp_types::Position) -> Option<(usize, u32)> {
    let (start, line) = lines.line(at.line)?;
    let (offset, column) = *columns_at(line, &[at.character])?.get(&at.character)?;
    Some((start + offset, column))
}

#[cfg(test)]
#[path = "text_tests.rs"]
mod tests;
