use code_contract::WorkspacePath;

use super::trimmed_edit;
use crate::change::splice::splice;

fn file() -> WorkspacePath {
    WorkspacePath::parse("src/a.ts").expect("a workspace path")
}

fn applied(before: &str, after: &str) -> String {
    let edit = trimmed_edit(&file(), before, after).expect("an edit");
    splice(before, &file(), &[edit]).expect("spliced text")
}

#[test]
fn text_that_did_not_change_has_no_edit() {
    assert!(trimmed_edit(&file(), "same\n", "same\n").is_none());
}

#[test]
fn the_edit_turns_the_old_text_into_the_new_text_for_a_change_an_insertion_and_a_deletion() {
    for (before, after) in [
        ("let a = v.string();\n", "let a = Schema.String;\n"),
        ("a\nb\n", "a\nxy\nb\n"),
        ("a\nxy\nb\n", "a\nb\n"),
        ("é = 1;\n", "é = 12;\n"),
        ("", "new\n"),
    ] {
        assert_eq!(applied(before, after), after);
    }
}

#[test]
fn the_edit_names_only_the_part_between_the_common_head_and_tail() {
    let edit = trimmed_edit(&file(), "one two three\n", "one 2 three\n").expect("an edit");
    assert_eq!(edit.new_text, "2");
    assert_eq!(edit.span.start().column.get(), 5);
    assert_eq!(edit.span.end().column.get(), 8);
}
