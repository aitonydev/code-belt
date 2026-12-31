//! The new text of a file after its planned edits. A span names characters by line and by a
//! one-based character column, so the byte of each end is found in the text that the change read.

use std::ops::Range;

use code_contract::{Edit, Position, Refusal, WorkspacePath};

use super::malformed;

/// The new text of one file: each edit replaces the bytes of its span. The edits must lie inside
/// the text and must not overlap.
pub(crate) fn splice(text: &str, file: &WorkspacePath, edits: &[Edit]) -> Result<String, Refusal> {
    let mut placed = Vec::with_capacity(edits.len());
    for edit in edits {
        let range = byte_range(text, edit).ok_or_else(|| malformed(&format!("an edit lies outside the text of {file}")))?;
        placed.push((range, edit.new_text.as_str()));
    }
    // An insertion at the place where a replacement starts goes before it: it replaces nothing, so
    // the two do not overlap, whatever order a server lists them in.
    placed.sort_by_key(|(range, _)| (range.start, range.end));
    let mut result = String::with_capacity(text.len());
    let mut at = 0;
    for (range, new_text) in placed {
        if range.start < at {
            return Err(malformed(&format!("two edits of {file} overlap")));
        }
        result.push_str(&text[at..range.start]);
        result.push_str(new_text);
        at = range.end;
    }
    result.push_str(&text[at..]);
    Ok(result)
}

/// The bytes that an edit replaces: from its start up to the first place after its end.
fn byte_range(text: &str, edit: &Edit) -> Option<Range<usize>> {
    let start = offset(text, edit.span.start())?;
    let end = offset(text, edit.span.end())?;
    (start <= end).then_some(start..end)
}

/// The byte of a position. A column past the end of a line is the place of its line ending.
pub(crate) fn offset(text: &str, at: Position) -> Option<usize> {
    let (line_start, rest) = line_at(text, at.line.get())?;
    let wanted = at.column.get();
    let mut column = 1;
    for (byte, character) in rest.char_indices() {
        if column == wanted {
            return Some(line_start + byte);
        }
        if character == '\n' {
            return None;
        }
        column += 1;
    }
    (column == wanted).then_some(line_start + rest.len())
}

/// The byte where a line starts, and the text from there to the end, for a line counted from 1.
fn line_at(text: &str, line: u32) -> Option<(usize, &str)> {
    let mut start = 0;
    for _ in 1..line {
        start += text.get(start..)?.find('\n')? + 1;
    }
    Some((start, text.get(start..)?))
}

#[cfg(test)]
#[path = "splice_tests.rs"]
mod tests;
