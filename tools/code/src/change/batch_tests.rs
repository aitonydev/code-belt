//! Where the edits of a batch land: the places of a swap, the lines of an insert, the edits that
//! overlap and the lines a file gains and loses. Every expected text is written out by hand.

use std::num::NonZeroU32;
use std::ops::Range;

use code_contract::{EditFault, WorkspacePath};

use super::{Piece, Side, applied, inserted, line_counts, overlapping, swapped};

fn file() -> WorkspacePath {
    WorkspacePath::parse("src/lib.rs").expect("a path")
}

fn number(value: u32) -> NonZeroU32 {
    NonZeroU32::new(value).expect("a position")
}

fn piece(position: u32, range: Range<usize>, new_text: &str) -> Piece {
    Piece { number: number(position), range, new_text: new_text.to_owned() }
}

/// The text after one swap of `old` for `new`, expected `count` times.
fn after_swap(text: &str, old: &str, new: &str, count: u32) -> Result<String, EditFault> {
    let taken = swapped(text, &file(), old, new, number(count))?;
    let pieces: Vec<Piece> = taken
        .into_iter()
        .map(|(range, new_text)| Piece { number: number(1), range, new_text })
        .collect();
    Ok(applied(text, &pieces))
}

#[test]
fn a_swap_takes_every_place_when_the_count_is_the_expected_one() {
    assert_eq!(
        after_swap("f(a);\nf(b);\n", "f(", "g(", 2),
        Ok("g(a);\ng(b);\n".to_owned())
    );
}

#[test]
fn a_swap_names_each_line_when_the_text_is_there_another_number_of_times() {
    let fault = after_swap("x\nf(a) + f(b)\nf(c)\n", "f(", "g(", 1);
    let lines = vec![number(2), number(2), number(3)];
    assert_eq!(
        fault,
        Err(EditFault::Found { file: file(), expected: number(1), lines })
    );
    assert_eq!(
        after_swap("a\n", "b", "c", 1),
        Err(EditFault::NotFound { file: file(), differs: None })
    );
}

type Differs = Option<(u32, Option<String>)>;

/// The line and text where the closest text of `text` first differs from an `old` text that is
/// not in it.
fn differs(text: &str, old: &str) -> Result<Differs, String> {
    match after_swap(text, old, "x", 1) {
        Err(EditFault::NotFound { differs, .. }) => {
            Ok(differs.map(|at| (at.line.get(), at.text.map(|line| line.as_str().to_owned()))))
        }
        other => Err(format!("{other:?}")),
    }
}

#[test]
fn a_text_that_is_not_found_names_where_the_closest_text_first_differs() {
    let text = "fn one() {\n    a();\n    b();\n    c();\n}\n";
    let line = |number: u32, held: &str| Ok(Some((number, Some(held.to_owned()))));
    assert_eq!(
        differs(text, "    a();\n    B();\n    c();"),
        line(3, "    b();"),
        "one line changed"
    );
    assert_eq!(
        differs(text, "a();\nb();"),
        line(2, "    a();"),
        "written without the indent"
    );
    assert_eq!(
        differs(text, "    a();\n    c();"),
        line(3, "    b();"),
        "a line was added in between"
    );
    assert_eq!(
        differs(text, "    c();\n}\nfn two() {"),
        Ok(Some((6, None))),
        "the file ends first"
    );
    assert_eq!(
        differs(text, "nothing();\nlike();\nthis();"),
        Ok(None),
        "nothing is close"
    );
}

#[test]
fn an_empty_new_text_removes_whole_lines_and_only_those() {
    assert_eq!(after_swap("a\nb\nc\n", "b", "", 1), Ok("a\nc\n".to_owned()));
    assert_eq!(
        after_swap("a\nb // x\nc\n", " // x", "", 1),
        Ok("a\nb\nc\n".to_owned()),
        "a text in the middle of a line leaves its line end"
    );
}

#[test]
fn a_file_with_crlf_line_ends_reads_both_texts_with_crlf() {
    assert_eq!(
        after_swap("a\r\nb\r\n", "a\nb", "c\nd", 1),
        Ok("c\r\nd\r\n".to_owned())
    );
}

/// The text after inserting `written` beside the bytes of `node`.
fn after_insert(text: &str, node: &str, written: &str, side: Side) -> Result<String, EditFault> {
    let start = text.find(node).expect("the node");
    let (at, new_text) = inserted(text, &(start..start + node.len()), written, side)?;
    Ok(applied(text, &[piece(1, at..at, &new_text)]))
}

#[test]
fn an_insert_stands_on_its_own_lines_at_the_indent_of_the_declaration() {
    let text = "impl A {\n    fn a() {}\n}\n";
    assert_eq!(
        after_insert(text, "fn a() {}", "\nfn b() {\n    1\n}", Side::After),
        Ok("impl A {\n    fn a() {}\n\n    fn b() {\n        1\n    }\n}\n".to_owned())
    );
    assert_eq!(
        after_insert(text, "fn a() {}", "#[cold]\n", Side::Before),
        Ok("impl A {\n    #[cold]\n\n    fn a() {}\n}\n".to_owned()),
        "a blank line at the end of the text stays"
    );
}

#[test]
fn an_insert_follows_a_separator_and_a_comment_but_not_other_code() {
    assert_eq!(
        after_insert(
            "struct A {\n    a: u8, // first\n}\n",
            "a: u8",
            "b: u8,",
            Side::After
        ),
        Ok("struct A {\n    a: u8, // first\n    b: u8,\n}\n".to_owned())
    );
    let shared = after_insert(
        "struct A; struct B;\n",
        "struct A;",
        "struct C;",
        Side::After,
    );
    assert!(
        matches!(shared, Err(EditFault::Refused { .. })),
        "{shared:?}"
    );
    let before = after_insert(
        "let a = 1; fn f() {}\n",
        "fn f() {}",
        "#[cold]",
        Side::Before,
    );
    assert!(
        matches!(before, Err(EditFault::Refused { .. })),
        "{before:?}"
    );
}

#[test]
fn edits_that_share_bytes_overlap_and_inserts_at_an_end_do_not() {
    let mut apart = vec![
        piece(2, 4..4, "x"),
        piece(1, 0..4, "y"),
        piece(3, 0..0, "z"),
    ];
    assert_eq!(overlapping(&mut apart), []);
    let order: Vec<u32> = apart.iter().map(|piece| piece.number.get()).collect();
    assert_eq!(order, [3, 1, 2], "an insert at the start stands first");
    let mut shared = vec![
        piece(1, 0..4, "y"),
        piece(2, 2..2, "x"),
        piece(3, 3..6, "w"),
    ];
    let faults: Vec<String> = overlapping(&mut shared)
        .iter()
        .map(ToString::to_string)
        .collect();
    assert_eq!(
        faults,
        ["edit 2: it overlaps edit 1", "edit 3: it overlaps edit 1"]
    );
}

#[test]
fn the_lines_a_file_gains_and_loses_are_those_a_line_diff_counts() {
    let text = "a\nb\nc\nd\n";
    let changed = [piece(1, 2..3, "B1\nB2"), piece(2, 6..8, "")];
    assert_eq!(line_counts(text, &changed), (2, 2));
    assert_eq!(line_counts(text, &[piece(1, 4..4, "x\n")]), (1, 0));
    let same_line = [piece(1, 0..1, "A"), piece(2, 1..1, "!")];
    assert_eq!(line_counts(text, &same_line), (1, 1));
    let kept_inside = [piece(1, 0..5, "A\nb\nC")];
    assert_eq!(line_counts(text, &kept_inside), (2, 2));
}
