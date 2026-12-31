//! One file's text, as `show` reads it: the place where each line starts, and the line, column,
//! span and printed source of any byte range.

use std::num::NonZeroU32;

use code_contract::{Lines, Position, Span, WorkspacePath};

/// One file's text with the place where each of its lines starts.
pub(crate) struct Text<'t> {
    pub file: &'t WorkspacePath,
    pub source: &'t str,
    pub(super) starts: Vec<usize>,
}

/// The place where each line of a text starts, from its first byte.
pub(super) fn line_starts(text: &str) -> Vec<usize> {
    std::iter::once(0)
        .chain(text.match_indices('\n').map(|(at, _)| at + 1))
        .collect()
}

/// The line that holds a byte, from 1, given the places where the lines start.
pub(super) fn line_of(starts: &[usize], byte: usize) -> NonZeroU32 {
    let index = starts.partition_point(|start| *start <= byte);
    u32::try_from(index)
        .ok()
        .and_then(NonZeroU32::new)
        .unwrap_or(NonZeroU32::MIN)
}

/// The lines of a stretch of bytes; its end is the first byte after it.
pub(super) fn lines_within(starts: &[usize], (start, end): (usize, usize)) -> Lines {
    Lines { first: line_of(starts, start), last: line_of(starts, end.saturating_sub(1).max(start)) }
}

impl<'t> Text<'t> {
    pub(crate) fn new(file: &'t WorkspacePath, text: &'t str) -> Self {
        Self { file, source: text, starts: line_starts(text) }
    }

    /// The lines of a stretch of bytes; its end is the first byte after it.
    pub(super) fn lines(&self, bytes: (usize, usize)) -> Lines {
        lines_within(&self.starts, bytes)
    }

    /// The text of whole lines, as the file holds them, without the ending of the last, and with
    /// every credential in it replaced by a label of its kind (`ait_core::redact`).
    /// `show` prints this text, in its text form and in its JSON, so no secret leaves here.
    pub(crate) fn source(&self, lines: Lines) -> String {
        let index = |line: NonZeroU32| usize::try_from(line.get() - 1).unwrap_or(usize::MAX);
        let start = self
            .starts
            .get(index(lines.first))
            .copied()
            .unwrap_or(self.source.len());
        let end = self
            .starts
            .get(index(lines.last) + 1)
            .copied()
            .unwrap_or(self.source.len());
        let held = self
            .source
            .get(start..end)
            .unwrap_or_default()
            .trim_end_matches(['\n', '\r']);
        ait_core::redact::redact(held).text().to_owned()
    }

    pub(crate) fn position(&self, byte: usize) -> Result<Position, String> {
        let line = line_of(&self.starts, byte);
        let position = || format!("byte {byte} is outside the printed source");
        let index = usize::try_from(line.get() - 1).map_err(|_| position())?;
        let start = *self.starts.get(index).ok_or_else(position)?;
        let before = self.source.get(start..byte).ok_or_else(position)?;
        let column = u32::try_from(before.chars().count().saturating_add(1))
            .ok()
            .and_then(NonZeroU32::new)
            .ok_or_else(position)?;
        Ok(Position { line, column })
    }

    pub(crate) fn span(&self, start: usize, end: usize) -> Result<Span, String> {
        Span::new(
            self.file.clone(),
            self.position(start)?,
            self.position(end)?,
        )
    }
}
