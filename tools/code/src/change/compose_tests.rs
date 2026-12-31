use code_contract::{EditRange, WorkspacePath};

use super::{changed_lines, compose, edited_text};
use crate::provider::Replacement;

fn file() -> WorkspacePath {
    WorkspacePath::parse("m.py").expect("a workspace path")
}

/// Replaces the first `old` of `text` with `new`.
fn edit(text: &str, old: &str, new: &str) -> Replacement {
    let start = text.find(old).expect("the text holds it");
    let at = |offset| crate::pattern::position_of(text, offset);
    let span = EditRange::new(file(), at(start), at(start + old.len())).expect("a range");
    Replacement { span, new_text: new.to_owned() }
}

fn applied(text: &str, edits: &[Replacement]) -> String {
    let edits: Vec<_> = edits
        .iter()
        .map(|r| code_contract::Edit { span: r.span.clone(), new_text: r.new_text.clone() })
        .collect();
    crate::change::splice::splice(text, &file(), &edits).expect("edits that fit the text")
}

const TEXT: &str = "from b import x\nfrom c import y\n\n\ndef use():\n    return b.old()\n";

#[test]
fn a_second_round_that_moves_a_renamed_line_and_leaves_the_body_keeps_both() {
    let first = [edit(TEXT, "c import", "a import"), edit(TEXT, "old", "new")];
    let middle = applied(TEXT, &first);
    let second = [edit(
        &middle,
        "from b import x\nfrom a import y\n",
        "from a import y\nfrom b import x\n",
    )];
    let composed = compose(&file(), TEXT, &first, &second).expect("the two rounds compose");
    assert_eq!(applied(TEXT, &composed), applied(&middle, &second));
    assert_eq!(composed.len(), 2, "the import block and the call");
}

#[test]
fn edits_that_touch_and_an_insertion_beside_one_merge() {
    let first = [edit(TEXT, "b import", "bb import")];
    let middle = applied(TEXT, &first);
    // An insertion right after the changed bytes, and a removal of a whole line.
    let insert = {
        let at = middle.find("bb").expect("the new name") + "bb import x".len();
        let at = crate::pattern::position_of(&middle, at);
        Replacement { span: EditRange::new(file(), at, at).expect("a place"), new_text: ", z".to_owned() }
    };
    let second = [insert, edit(&middle, "from c import y\n", "")];
    let composed = compose(&file(), TEXT, &first, &second).expect("the two rounds compose");
    assert_eq!(applied(TEXT, &composed), applied(&middle, &second));
}

#[test]
fn a_second_round_with_nothing_to_do_gives_the_first() {
    let first = [edit(TEXT, "old", "new")];
    let composed = compose(&file(), TEXT, &first, &[]).expect("one round");
    assert_eq!(applied(TEXT, &composed), applied(TEXT, &first));
}

#[test]
fn the_changed_lines_of_a_text_are_one_edit_that_makes_the_other() {
    let before = "import sys\nimport os\n\nprint(os, sys)\n";
    let after = "import os\nimport sys\n\nprint(os, sys)\n";
    let edits = changed_lines(&file(), before, after).expect("edits");
    assert_eq!(edits.len(), 1);
    assert_eq!(
        (
            edits[0].span.start().line.get(),
            edits[0].span.end().line.get()
        ),
        (1, 3)
    );
    assert_eq!(edits[0].new_text, "import os\nimport sys\n");
    assert_eq!(
        compose(&file(), before, &[], &edits)
            .expect("composed")
            .len(),
        1
    );
    assert!(
        changed_lines(&file(), before, before)
            .expect("no edit")
            .is_empty()
    );
    let last = changed_lines(&file(), "a\nb", "a\nc").expect("a last line");
    assert_eq!(edited_text(&file(), "a\nb", &last).expect("text"), "a\nc");
}
