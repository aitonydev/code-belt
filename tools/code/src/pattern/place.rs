//! Where a byte range of a file lies, as the contract states it: a line and a column that count
//! characters from 1, with the span ending at the first place after it.

use std::num::NonZeroU32;
use std::ops::Range;

use code_contract::{LineText, Position, Span, WorkspacePath};

/// The position of one byte offset in a text. An offset inside a character is taken as the start of
/// that character.
pub(crate) fn position(text: &str, offset: usize) -> Position {
    let before = &text[..offset.min(text.len())];
    let line_start = before.rfind('\n').map_or(0, |newline| newline + 1);
    Position { line: one_more(before.matches('\n').count()), column: one_more(before[line_start..].chars().count()) }
}

/// The text of one file with the start of each line, for the places of many ranges. A place is then
/// found without a walk from the start of the text.
pub(super) struct Places<'t> {
    pub(super) file: &'t WorkspacePath,
    pub(super) text: &'t str,
    lines: Vec<usize>,
}

impl<'t> Places<'t> {
    pub(super) fn of(file: &'t WorkspacePath, text: &'t str) -> Self {
        let lines = std::iter::once(0)
            .chain(text.match_indices('\n').map(|(at, _)| at + 1))
            .collect();
        Self { file, text, lines }
    }

    /// The number of the line that holds `offset`, from 0, and where the line starts.
    fn line(&self, offset: usize) -> (usize, usize) {
        let number = self
            .lines
            .partition_point(|start| *start <= offset)
            .saturating_sub(1);
        (number, self.lines.get(number).copied().unwrap_or_default())
    }

    pub(super) fn position(&self, offset: usize) -> Position {
        let offset = offset.min(self.text.len());
        let (number, start) = self.line(offset);
        let column = self.text[start..offset].chars().count();
        Position { line: one_more(number), column: one_more(column) }
    }

    /// The span of a byte range, or none when the range holds no character.
    pub(super) fn span(&self, bytes: &Range<usize>) -> Option<Span> {
        Span::new(
            self.file.clone(),
            self.position(bytes.start),
            self.position(bytes.end),
        )
        .ok()
    }

    /// The line where a range starts, cut to the part of that line the range covers. The text of a
    /// line keeps its characters whole, as the contract's `LineText` requires.
    pub(super) fn line_of(&self, bytes: &Range<usize>) -> Option<LineText> {
        let (number, start) = self.line(bytes.start);
        let end = self.lines.get(number + 1).copied();
        let line = self.text[start..end.unwrap_or(self.text.len())].trim_end_matches(['\r', '\n']);
        let cut_end = bytes.end.min(start + line.len()).max(bytes.start);
        LineText::around(line, bytes.start - start..cut_end - start).ok()
    }
}

/// A count from 0 as the contract counts, from 1.
fn one_more(count: usize) -> NonZeroU32 {
    u32::try_from(count)
        .ok()
        .and_then(|count| NonZeroU32::MIN.checked_add(count))
        .unwrap_or(NonZeroU32::MAX)
}

#[cfg(test)]
#[path = "place_tests.rs"]
mod tests;
