//! The names that an edit of a server writes anew. jdtls may replace one stretch that holds unchanged
//! code too, so a place inside its edit is not always renamed.

use code_contract::WorkspacePath;
use lsp_types::Range;

use crate::workspace::occurrence_at;

use super::failure::{Failure, failed};
use super::rename::Replacement;
use super::rename_implementations::range_of;
use super::text::{Lines, byte_range, edit_range_of, position_at};

/// One edit of a rename as the edits of the names that it changes, when it changes nothing else:
/// the same names renamed, and the code between them left alone. An edit that changes anything else
/// stays whole.
pub(super) fn names_alone(
    file: &WorkspacePath,
    (text, lines): (&str, &Lines<'_>),
    edit: Replacement,
    names: (&str, &str),
) -> Result<Vec<Replacement>, Failure> {
    if edit.new_text == names.1 {
        return Ok(vec![edit]);
    }
    let misplaced = || failed("an edit of the rename has invalid source positions");
    let span = position_at(lines, edit.span.start()).zip(position_at(lines, edit.span.end()));
    let bytes = span
        .and_then(|(start, end)| byte_range(lines, Range::new(start, end)))
        .ok_or_else(misplaced)?;
    let Some(offsets) = renamed_offsets(
        text.get(bytes.clone()).ok_or_else(misplaced)?,
        &edit.new_text,
        names,
    ) else {
        return Ok(vec![edit]);
    };
    offsets
        .into_iter()
        .map(|offset| {
            let start = bytes.start + offset;
            let at = occurrence_at(text, start, start + names.0.len()).map_err(failed)?;
            let span = edit_range_of(file, lines, range_of(&at, text)).ok_or_else(misplaced)?;
            Ok(Replacement { span, new_text: names.1.to_owned() })
        })
        .collect()
}

/// Where `new` writes the name `to` in place of a whole-word `from` of `old`, as offsets in
/// `old`, when that is the only difference between them. `None` when they differ otherwise.
fn renamed_offsets(old: &str, new: &str, (from, to): (&str, &str)) -> Option<Vec<usize>> {
    let word = |at: Option<char>| at.is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '$');
    let (mut i, mut j, mut found) = (0, 0, Vec::new());
    while let Some(c) = old[i..].chars().next() {
        let after = old[i..]
            .get(from.len()..)
            .and_then(|rest| rest.chars().next());
        if old[i..].starts_with(from) && !word(old[..i].chars().next_back()) && !word(after) && new[j..].starts_with(to) {
            found.push(i);
            (i, j) = (i + from.len(), j + to.len());
        } else {
            new[j..].starts_with(c).then_some(())?;
            (i, j) = (i + c.len_utf8(), j + c.len_utf8());
        }
    }
    (j == new.len()).then_some(found)
}

#[cfg(test)]
mod tests {
    use code_contract::{EditRange, Position, WorkspacePath};

    use super::{Lines, Replacement, names_alone, renamed_offsets};

    #[test]
    fn an_edit_renames_only_the_names_it_writes_anew_and_nothing_when_it_changes_more() {
        let names = ("preprocess", "transformRequest");
        let old = "preprocess(r);\n}\n\nT preprocess(List<P> p) {}\nx.preprocessAll();";
        let new = "transformRequest(r);\n}\n\nT preprocess(List<P> p) {}\nx.preprocessAll();";
        assert_eq!(renamed_offsets(old, new, names), Some(vec![0]));

        let both = "transformRequest(r);\n}\n\nT transformRequest(List<P> p) {}\nx.preprocessAll();";
        assert_eq!(renamed_offsets(old, both, names), Some(vec![0, 20]));

        assert_eq!(
            renamed_offsets(old, "transformRequest(r);\n}\n", names),
            None
        );
    }

    #[test]
    fn a_wide_edit_becomes_the_edits_of_the_names_it_changes() {
        let file = WorkspacePath::parse("Owner.java").expect("a path");
        let text = "class Owner {\n  void a() { add(pet); }\n  void add(int x) {}\n}\n";
        let span = |from: (u32, u32), to: (u32, u32)| {
            let one_based = |number| std::num::NonZeroU32::new(number).expect("a number from 1");
            let at = |(line, column)| Position { line: one_based(line), column: one_based(column) };
            EditRange::new(file.clone(), at(from), at(to)).expect("a range")
        };
        let spans = |new_text: &str| {
            let edit = Replacement { span: span((2, 3), (3, 21)), new_text: new_text.to_owned() };
            let lines = Lines::of(text);
            let edits = names_alone(&file, (text, &lines), edit, ("add", "put"))
                .ok()
                .expect("edits");
            edits
                .into_iter()
                .map(|edit| (edit.span, edit.new_text))
                .collect::<Vec<_>>()
        };
        let call_alone = "void a() { put(pet); }\n  void add(int x) {}";
        assert_eq!(
            spans(call_alone),
            [(span((2, 14), (2, 17)), "put".to_owned())]
        );
        let unchanged = "void a() { add(pet); }\n  void add(int x) {}";
        assert_eq!(spans(unchanged), []);
        let more = "void a() { put(this.pet); }\n  void add(int x) {}";
        assert_eq!(spans(more), [(span((2, 3), (3, 21)), more.to_owned())]);
    }
}
