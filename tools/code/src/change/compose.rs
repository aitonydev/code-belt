//! Two rounds of edits of one file as one. The second round is written against the text that the
//! first one makes, and the result names places of the text that the plan read.

use std::ops::Range;

use code_contract::{EditRange, Position, Refusal, WorkspacePath};

use super::{malformed, splice};
use crate::provider::Replacement;

/// Bytes of a text, and what takes their place.
type Change<'e> = (Range<usize>, &'e str);

/// The edits of `text` that do what `first` and then `second` do: `second` names places of the text
/// that `first` makes. Edits that touch merge into one.
pub(crate) fn compose(
    file: &WorkspacePath,
    text: &str,
    first: &[Replacement],
    second: &[Replacement],
) -> Result<Vec<Replacement>, Refusal> {
    let first = changes(file, text, first)?;
    let middle = applied(text, &first);
    let second = changes(file, &middle, second)?;
    // Each change of the first round as the bytes it takes in the middle text, with the bytes it
    // adds and removes there.
    let (mut added, mut removed) = (0, 0);
    let made: Vec<(Range<usize>, usize, usize)> = first
        .iter()
        .map(|(at, new)| {
            let start = at.start + added - removed;
            added += new.len();
            removed += at.len();
            (start..start + new.len(), new.len(), at.len())
        })
        .collect();
    // The place of the read text that the byte `end` of the middle text stands for, counting the
    // changes that end before it, and with `inside` the one that starts at it.
    let read = |end: usize, inside: bool| -> usize {
        let before = made
            .iter()
            .filter(|(at, ..)| at.start < end || (inside && at.start == end));
        let (added, removed) = before.fold((0, 0), |(added, removed), (_, new, old)| {
            (added + new, removed + old)
        });
        end + removed - added
    };
    let at = |offset| crate::pattern::position_of(text, offset);
    merged(
        made.iter()
            .map(|(at, ..)| at)
            .chain(second.iter().map(|(at, _)| at)),
    )
    .into_iter()
    .map(|cluster| {
        let (start, end) = (read(cluster.start, false), read(cluster.end, true));
        let within: Vec<Change<'_>> = second
            .iter()
            .filter(|(at, _)| cluster.start <= at.start && at.end <= cluster.end)
            .map(|(at, new)| (at.start - cluster.start..at.end - cluster.start, *new))
            .collect();
        let new_text = applied(&middle[cluster], &within);
        let span = EditRange::new(file.clone(), at(start), at(end)).map_err(|reason| malformed(&reason))?;
        Ok(Replacement { span, new_text })
    })
    .collect()
}

/// The text that the edits of `file` make of `text`.
pub(crate) fn edited_text(file: &WorkspacePath, text: &str, edits: &[Replacement]) -> Result<String, Refusal> {
    changes(file, text, edits).map(|changes| applied(text, &changes))
}

/// The one edit of `before` that makes `after` of it: the lines from the first that differs to the
/// last. None when the two are the same.
pub(crate) fn changed_lines(file: &WorkspacePath, before: &str, after: &str) -> Result<Vec<Replacement>, Refusal> {
    if before == after {
        return Ok(Vec::new());
    }
    let old: Vec<&str> = before.split_inclusive('\n').collect();
    let new: Vec<&str> = after.split_inclusive('\n').collect();
    let head = old
        .iter()
        .zip(&new)
        .take_while(|(old, new)| old == new)
        .count();
    let ((kept, old), new) = (old.split_at(head), new.split_at(head).1);
    let tail = old
        .iter()
        .rev()
        .zip(new.iter().rev())
        .take_while(|(old, new)| old == new)
        .count();
    let changed = old.split_at(old.len() - tail).0;
    let bytes = |lines: &[&str]| lines.iter().map(|line| line.len()).sum::<usize>();
    let (start, end) = (bytes(kept), bytes(kept) + bytes(changed));
    let at = |offset| crate::pattern::position_of(before, offset);
    let span = EditRange::new(file.clone(), at(start), at(end)).map_err(|reason| malformed(&reason))?;
    Ok(vec![Replacement {
        span,
        new_text: new.split_at(new.len() - tail).0.concat(),
    }])
}

/// The edits as bytes of `text`, in order.
fn changes<'e>(file: &WorkspacePath, text: &str, edits: &'e [Replacement]) -> Result<Vec<Change<'e>>, Refusal> {
    let byte = |position: Position| splice::offset(text, position);
    let mut changes = edits
        .iter()
        .map(|edit| {
            byte(edit.span.start())
                .zip(byte(edit.span.end()))
                .filter(|(start, end)| start <= end)
                .map(|(start, end)| (start..end, edit.new_text.as_str()))
                .ok_or_else(|| malformed(&format!("an edit lies outside the text of {file}")))
        })
        .collect::<Result<Vec<_>, _>>()?;
    changes.sort_by_key(|(at, _)| (at.start, at.end));
    let overlap = changes
        .iter()
        .zip(changes.iter().skip(1))
        .any(|((before, _), (after, _))| after.start < before.end);
    (!overlap)
        .then_some(changes)
        .ok_or_else(|| malformed(&format!("two edits of {file} overlap")))
}

/// The text with each change made; the changes are in order and do not overlap.
fn applied(text: &str, changes: &[Change<'_>]) -> String {
    let mut result = String::with_capacity(text.len());
    let mut kept_from = 0;
    for (at, new) in changes {
        result.push_str(&text[kept_from..at.start]);
        result.push_str(new);
        kept_from = at.end;
    }
    result.push_str(&text[kept_from..]);
    result
}

/// The ranges joined where they overlap or touch, in order.
fn merged<'r>(ranges: impl Iterator<Item = &'r Range<usize>>) -> Vec<Range<usize>> {
    let mut ranges: Vec<_> = ranges.cloned().collect();
    ranges.sort_by_key(|range| (range.start, range.end));
    let mut joined: Vec<Range<usize>> = Vec::new();
    for range in ranges {
        match joined.last_mut() {
            Some(last) if range.start <= last.end => last.end = last.end.max(range.end),
            _ => joined.push(range),
        }
    }
    joined
}

#[cfg(test)]
#[path = "compose_tests.rs"]
mod tests;
