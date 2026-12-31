//! The byte geometry of a plan's spans: columns count characters, a span may cross lines, and an
//! edit outside the text or over another edit is refused.

use code_contract::{Edit, EditRange, Position, WorkspacePath};

use super::splice;
use crate::change::edit_fixtures::edit as edit_in;

fn file() -> WorkspacePath {
    WorkspacePath::parse("src/a.rs").expect("a workspace path")
}

fn edit(from: (u32, u32), to: (u32, u32), new_text: &str) -> Edit {
    edit_in("src/a.rs", from, to, new_text)
}

#[test]
fn a_zero_width_edit_inserts_text_at_its_position() {
    let file = WorkspacePath::parse("src/lib.rs").expect("a source file");
    let at = Position {
        line: std::num::NonZeroU32::new(2).expect("a line"),
        column: std::num::NonZeroU32::new(1).expect("a column"),
    };
    let insertion = Edit {
        span: EditRange::new(file.clone(), at, at).expect("an insertion point"),
        new_text: "fn extracted() {}\n".to_owned(),
    };
    assert_eq!(
        splice("fn original() {}\n", &file, &[insertion]).expect("spliced text"),
        "fn original() {}\nfn extracted() {}\n"
    );
}

#[test]
fn a_span_on_one_line_is_replaced() {
    let result = splice("let a = b;\n", &file(), &[edit((1, 5), (1, 6), "x")]);
    assert_eq!(result.as_deref(), Ok("let x = b;\n"));
}

#[test]
fn columns_count_characters_not_bytes() {
    let result = splice("é = 1;\n", &file(), &[edit((1, 1), (1, 2), "e")]);
    assert_eq!(result.as_deref(), Ok("e = 1;\n"));
}

#[test]
fn a_span_can_cross_lines() {
    let result = splice("a\nb\nc\n", &file(), &[edit((1, 1), (3, 1), "Z")]);
    assert_eq!(result.as_deref(), Ok("Zc\n"));
}

#[test]
fn the_column_after_the_last_character_is_the_line_ending() {
    let result = splice("ab\ncd\n", &file(), &[edit((1, 3), (2, 1), "!")]);
    assert_eq!(result.as_deref(), Ok("ab!cd\n"));
}

#[test]
fn edits_apply_in_position_order_whatever_their_order_in_the_plan() {
    let edits = [edit((1, 3), (1, 4), "C"), edit((1, 1), (1, 2), "A")];
    assert_eq!(splice("abc\n", &file(), &edits).as_deref(), Ok("AbC\n"));
}

#[test]
fn overlapping_edits_are_refused() {
    let edits = [edit((1, 1), (1, 4), "x"), edit((1, 3), (1, 5), "y")];
    assert!(splice("abcdef\n", &file(), &edits).is_err());
}

#[test]
fn an_edit_past_the_text_is_refused() {
    assert!(splice("ab\n", &file(), &[edit((5, 1), (5, 2), "x")]).is_err());
}

#[test]
fn a_column_past_its_line_is_refused_and_not_read_from_the_next_line() {
    assert!(splice("ab\ncd\n", &file(), &[edit((1, 9), (1, 10), "x")]).is_err());
}

#[test]
fn an_insertion_where_a_replacement_starts_goes_before_it_in_either_order() {
    let at = EditRange::new(
        file(),
        crate::change::edit_fixtures::at(1, 1),
        crate::change::edit_fixtures::at(1, 1),
    );
    let insert = Edit { span: at.expect("an insertion point"), new_text: "x = a\n".to_owned() };
    let replace = edit((1, 1), (1, 2), "x");
    for edits in [[insert.clone(), replace.clone()], [replace, insert]] {
        assert_eq!(splice("a\n", &file(), &edits).as_deref(), Ok("x = a\nx\n"));
    }
}
