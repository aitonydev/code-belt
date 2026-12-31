//! Where each edit of a batch lands in the bytes read at the start: the places of a swap, the lines
//! of an insert, the edits that overlap, the new text of a file and the lines it gains and loses.
//! Pure: nothing here reads or writes the disk.

use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::num::NonZeroU32;
use std::ops::Range;

use code_contract::{BadEdit, DifferingLine, EditFault, WorkspacePath};
use similar::{Algorithm, DiffOp};

use super::replace::indented;
use crate::workspace::printed_line;

/// One replacement of bytes of a file, from the edit at position `number` of the batch. An empty
/// range inserts.
pub(crate) struct Piece {
    pub(crate) number: NonZeroU32,
    pub(crate) range: Range<usize>,
    pub(crate) new_text: String,
}

/// Which side of a declaration an insert goes to.
#[derive(Clone, Copy)]
pub(crate) enum Side {
    Before,
    After,
}

/// The places of an exact swap and what each takes: the old text must stand in `text` as many times
/// as `expected` says. A file with CRLF line ends reads both texts with CRLF, and an empty new text
/// removes whole lines with their line ends.
pub(crate) fn swapped(
    text: &str,
    file: &WorkspacePath,
    old: &str,
    new: &str,
    expected: NonZeroU32,
) -> Result<Vec<(Range<usize>, String)>, EditFault> {
    if old.is_empty() {
        return Err(refused("the old text is empty"));
    }
    let (old, new) = (in_line_ends_of(text, old), in_line_ends_of(text, new));
    let found: Vec<usize> = text.match_indices(old.as_str()).map(|(at, _)| at).collect();
    if u32::try_from(found.len()).ok() != Some(expected.get()) {
        return Err(miscounted(text, file, &old, &found, expected));
    }
    Ok(found
        .into_iter()
        .map(|start| {
            let range = start..start + old.len();
            (with_line_end(text, range, &old, &new), new.clone())
        })
        .collect())
}

/// The fault of a swap whose old text is not there as often as the edit expects.
fn miscounted(text: &str, file: &WorkspacePath, old: &str, found: &[usize], expected: NonZeroU32) -> EditFault {
    if found.is_empty() {
        return EditFault::NotFound { file: file.clone(), differs: closest(text, old) };
    }
    let lines = found.iter().map(|at| line_of(text, *at)).collect();
    EditFault::Found { file: file.clone(), expected, lines }
}

/// The line that holds a byte, from 1.
fn line_of(text: &str, at: usize) -> NonZeroU32 {
    let before = text[..at].matches('\n').count();
    u32::try_from(before + 1)
        .ok()
        .and_then(NonZeroU32::new)
        .unwrap_or(NonZeroU32::MAX)
}

/// `written` in the line ends of `text`: with CRLF when the file has them and the text has none.
fn in_line_ends_of(text: &str, written: &str) -> String {
    if text.contains("\r\n") && !written.contains('\r') {
        written.replace('\n', "\r\n")
    } else {
        written.to_owned()
    }
}

/// The bytes that a swap takes: the match, and its line end too when an empty new text removes
/// whole lines, so that no blank line is left in their place.
fn with_line_end(text: &str, found: Range<usize>, old: &str, new: &str) -> Range<usize> {
    let whole_lines = new.is_empty() && !old.ends_with('\n') && starts_a_line(text, found.start);
    let line_end = ["\r\n", "\n"]
        .into_iter()
        .find(|end| whole_lines && text[found.end..].starts_with(end));
    found.start..found.end + line_end.map_or(0, str::len)
}

fn starts_a_line(text: &str, at: usize) -> bool {
    text[..at].is_empty() || text[..at].ends_with('\n')
}

/// Where the text of an insert goes and what goes there: lines of its own before the first line of
/// the declaration `node`, or after its last line, at the indent of the declaration. A declaration
/// that shares its line with other code takes no insert.
pub(crate) fn inserted(text: &str, node: &Range<usize>, written: &str, side: Side) -> Result<(usize, String), EditFault> {
    let line_start = text[..node.start].rfind('\n').map_or(0, |at| at + 1);
    let first_line = &text[line_start..];
    let indent = &first_line[..first_line.len() - first_line.trim_start_matches([' ', '\t']).len()];
    let block = indented_block(indent, written)?;
    let (at, block) = match side {
        Side::Before if text[line_start..node.start].trim().is_empty() => (line_start, format!("{block}\n")),
        Side::Before => {
            return Err(refused(
                "other code stands before the declaration on its first line",
            ));
        }
        Side::After => (end_of_last_line(text, node)?, format!("\n{block}")),
    };
    Ok((at, in_line_ends_of(text, &block)))
}

/// The place where the last line of a declaration ends, before its line end. Only separators and a
/// comment may follow the declaration on that line.
fn end_of_last_line(text: &str, node: &Range<usize>) -> Result<usize, EditFault> {
    let held = &text[..node.end];
    let end = match held.strip_suffix('\n') {
        Some(line) => line.len(),
        None => text[node.end..]
            .find('\n')
            .map_or(text.len(), |at| node.end + at),
    };
    let end = end - usize::from(text[..end].ends_with('\r'));
    let rest = text.get(node.end..end).unwrap_or_default();
    let rest = rest
        .trim_start()
        .trim_start_matches([',', ';'])
        .trim_start();
    let is_comment = ["//", "/*", "#", "--"]
        .iter()
        .any(|mark| rest.starts_with(mark));
    if rest.is_empty() || is_comment {
        Ok(end)
    } else {
        Err(refused(
            "other code follows the declaration on its last line",
        ))
    }
}

/// The lines of an insert at `indent`: the margin that all its lines share goes, and the blank
/// lines above and below it stay as written.
fn indented_block(indent: &str, written: &str) -> Result<String, EditFault> {
    let written = written.replace("\r\n", "\n");
    let core = written.trim_matches('\n');
    if core.trim().is_empty() {
        return Err(refused("the new text is empty"));
    }
    let above = written.len() - written.trim_start_matches('\n').len();
    let below = written.len() - written.trim_end_matches('\n').len();
    Ok(format!(
        "{}{indent}{}{}",
        "\n".repeat(above),
        indented(indent, core),
        "\n".repeat(below)
    ))
}

/// The pieces of one file in the order they are written, and each edit that overlaps an earlier
/// one. Two inserts at one place keep the order of the batch, and an insert at either end of a
/// replaced range does not overlap it.
pub(crate) fn overlapping(pieces: &mut [Piece]) -> Vec<BadEdit> {
    pieces.sort_by_key(|piece| (piece.range.start, !piece.range.is_empty(), piece.number));
    let mut reach: Option<(usize, NonZeroU32)> = None;
    let mut faults = Vec::new();
    for piece in pieces.iter() {
        if let Some((_, other)) = reach.filter(|(end, _)| piece.range.start < *end) {
            let (with, edit) = (piece.number.min(other), piece.number.max(other));
            faults.push(BadEdit { edit, fault: EditFault::Overlaps { with } });
        }
        if !piece.range.is_empty() && reach.is_none_or(|(end, _)| piece.range.end > end) {
            reach = Some((piece.range.end, piece.number));
        }
    }
    faults
}

/// The text with every piece in place. The pieces are in order and do not overlap.
pub(crate) fn applied(text: &str, pieces: &[Piece]) -> String {
    spliced(text, 0..text.len(), pieces)
}

/// The bytes of `region` with the pieces that lie in it in place.
fn spliced(text: &str, region: Range<usize>, pieces: &[Piece]) -> String {
    let mut result = String::new();
    let mut at = region.start;
    for piece in pieces {
        result.push_str(&text[at..piece.range.start]);
        result.push_str(&piece.new_text);
        at = piece.range.end;
    }
    result.push_str(&text[at..region.end]);
    result
}

/// The lines that the pieces add to a text and remove from it, as a line diff counts them: each run
/// of pieces that share lines is compared as old and new lines. The pieces are in order and do not
/// overlap.
pub(crate) fn line_counts(text: &str, pieces: &[Piece]) -> (u32, u32) {
    let mut runs: Vec<(Range<usize>, Range<usize>)> = Vec::new();
    for (index, piece) in pieces.iter().enumerate() {
        let lines = lines_around(text, &piece.range);
        match runs.last_mut() {
            Some((region, held)) if lines.start < region.end => {
                region.end = region.end.max(lines.end);
                held.end = index + 1;
            }
            _ => runs.push((lines, index..index + 1)),
        }
    }
    runs.into_iter()
        .fold((0, 0), |(added, removed), (region, held)| {
            let old: Vec<&str> = text[region.clone()].lines().collect();
            let new = spliced(text, region, pieces.get(held).unwrap_or_default());
            let new: Vec<&str> = new.lines().collect();
            let kept: usize = agreeing(Algorithm::Myers, &old, &new)
                .map(|(_, _, len)| len)
                .sum();
            let count = |lines: usize| u32::try_from(lines - kept).unwrap_or(u32::MAX);
            (added + count(new.len()), removed + count(old.len()))
        })
}

/// The whole lines that a range touches, with the line end of the last.
fn lines_around(text: &str, range: &Range<usize>) -> Range<usize> {
    let start = text[..range.start].rfind('\n').map_or(0, |at| at + 1);
    if !range.is_empty() && text[..range.end].ends_with('\n') {
        return start..range.end;
    }
    let end = text[range.end..]
        .find('\n')
        .map_or(text.len(), |at| range.end + at + 1);
    start..end
}

/// The most pairs of lines that one comparison reads: beyond them, no line counts as agreeing.
const COMPARED_PAIRS: usize = 1 << 24;

/// The runs of lines that both texts hold, as `similar` aligns them.
fn agreeing(algorithm: Algorithm, old: &[&str], new: &[&str]) -> impl Iterator<Item = (usize, usize, usize)> {
    let ops = if old.len().saturating_mul(new.len()) > COMPARED_PAIRS {
        Vec::new()
    } else {
        similar::capture_diff_slices(algorithm, old, new)
    };
    ops.into_iter().filter_map(|op| match op {
        DiffOp::Equal { old_index, new_index, len } => Some((old_index, new_index, len)),
        _ => None,
    })
}

fn trimmed<'t>(lines: &[&'t str]) -> Vec<&'t str> {
    lines.iter().map(|line| line.trim()).collect()
}

/// Where `text` comes closest to an `old` text that is not in it: the start at which the most
/// lines agree, without their indent, and the first line there that is not the old one. Nothing,
/// when no start holds at least half the lines.
fn closest(text: &str, old: &str) -> Option<DifferingLine> {
    let (file, wanted): (Vec<&str>, Vec<&str>) = (text.lines().collect(), old.lines().collect());
    let (held, sought) = (trimmed(&file), trimmed(&wanted));
    let mut starts: BTreeMap<usize, usize> = BTreeMap::new();
    for (old_index, new_index, len) in agreeing(Algorithm::Patience, &sought, &held) {
        let Some(start) = new_index.checked_sub(old_index) else {
            continue;
        };
        let lines = sought.iter().skip(old_index).take(len);
        *starts.entry(start).or_default() += lines.filter(|line| !line.is_empty()).count();
    }
    let (start, agreed) = starts
        .into_iter()
        .max_by_key(|&(start, agreed)| (agreed, Reverse(start)))?;
    let sought = sought.iter().filter(|line| !line.is_empty()).count();
    if agreed == 0 || agreed * 2 < sought {
        return None;
    }
    let at = start
        + wanted
            .iter()
            .enumerate()
            .position(|(index, line)| file.get(start + index) != Some(line))?;
    Some(DifferingLine {
        line: NonZeroU32::new(u32::try_from(at + 1).ok()?)?,
        text: file.get(at).and_then(|line| printed_line(line, 0..0).ok()),
    })
}

pub(crate) fn refused(reason: &str) -> EditFault {
    EditFault::Refused { reason: reason.to_owned() }
}

#[cfg(test)]
#[path = "batch_tests.rs"]
mod tests;
