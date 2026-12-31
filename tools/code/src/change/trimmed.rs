//! The one edit that turns a file into its new text: the span from the first byte that differs to
//! the last, so that a plan of a settled rewrite names where each file changes.

use code_contract::{Edit, EditRange, WorkspacePath};

use crate::pattern::position_of;

/// The edit that makes `before` into `after`, or none when they are the same text.
pub(crate) fn trimmed_edit(file: &WorkspacePath, before: &str, after: &str) -> Option<Edit> {
    if before == after {
        return None;
    }
    let head = common_head(before, after);
    let tail = common_tail(&before[head..], &after[head..]);
    let (end_before, end_after) = (before.len() - tail, after.len() - tail);
    let range = EditRange::new(
        file.clone(),
        position_of(before, head),
        position_of(before, end_before),
    )
    .ok()?;
    Some(Edit { span: range, new_text: after[head..end_after].to_owned() })
}

fn common_head(left: &str, right: &str) -> usize {
    left.char_indices()
        .zip(right.chars())
        .find(|((_, first), second)| first != second)
        .map_or_else(|| left.len().min(right.len()), |((at, _), _)| at)
}

fn common_tail(left: &str, right: &str) -> usize {
    left.chars()
        .rev()
        .zip(right.chars().rev())
        .take_while(|(first, second)| first == second)
        .map(|(character, _)| character.len_utf8())
        .sum()
}

#[cfg(test)]
#[path = "trimmed_tests.rs"]
mod tests;
