use code_contract::WorkspacePath;
use lsp_types::{Position, Range};

use std::collections::BTreeMap;

use super::{closed_over_links, range_of, spelling_files, unrenamed};
use crate::provider::rename::Replacement;
use crate::provider::text::{Lines, edit_range_of};
use crate::workspace::Candidate;
use code_contract::EditRange;
use std::collections::BTreeSet;

const TEXT: &str = "final class Circle implements Sized {\n    @Override\n    public double getSize() {\n        return getSize();\n    }\n}\n";

const PYTHON: &str = "class Base:\n    def invoke(self):\n        return 1\n\nclass Child(Base):\n    def invoke(self):\n        return super().invoke()\n";

fn file() -> WorkspacePath {
    WorkspacePath::parse("src/Circle.java").expect("workspace path")
}

fn range(line: u32, from: u32, to: u32) -> Range {
    Range::new(Position::new(line, from), Position::new(line, to))
}

#[test]
fn an_implementation_that_the_rename_left_with_the_old_name_is_renamed() {
    let renames = unrenamed(
        &file(),
        TEXT,
        &[range(2, 18, 25)],
        &[],
        ("getSize", "getMeasure"),
    )
    .unwrap_or_else(|_| panic!("the ranges lie in the text"));

    assert_eq!(renames.len(), 1);
    assert_eq!(renames[0].new_text, "getMeasure");
    assert_eq!(renames[0].span.to_string(), "src/Circle.java:3:19-3:26");
}

#[test]
fn a_python_override_left_by_the_rename_is_renamed_after_the_call_site() {
    let file = WorkspacePath::parse("src/commands.py").expect("workspace path");
    let renames = unrenamed(
        &file,
        PYTHON,
        &[range(5, 8, 14)],
        &[],
        ("invoke", "execute"),
    )
    .unwrap_or_else(|_| panic!("the override range lies in the text"));

    assert_eq!(renames.len(), 1);
    assert_eq!(renames[0].new_text, "execute");
    assert_eq!(renames[0].span.to_string(), "src/commands.py:6:9-6:15");
}

#[test]
fn an_implementation_that_an_edit_covers_or_that_has_another_name_is_left_alone() {
    let lines = Lines::of(TEXT);
    let covering = Replacement {
        span: edit_range_of(&file(), &lines, range(2, 18, 25)).expect("range"),
        new_text: "getMeasure".to_owned(),
    };

    assert!(
        unrenamed(
            &file(),
            TEXT,
            &[range(2, 18, 25)],
            &[covering],
            ("getSize", "getMeasure")
        )
        .unwrap_or_else(|_| panic!("the ranges lie in the text"))
        .is_empty()
    );
    assert!(
        unrenamed(
            &file(),
            TEXT,
            &[range(0, 12, 18)],
            &[],
            ("getSize", "getMeasure")
        )
        .unwrap_or_else(|_| panic!("the ranges lie in the text"))
        .is_empty()
    );
}

#[test]
fn a_range_outside_the_text_is_an_error_and_never_a_skipped_implementation() {
    assert!(
        unrenamed(
            &file(),
            TEXT,
            &[range(40, 0, 3)],
            &[],
            ("getSize", "getMeasure")
        )
        .is_err()
    );
}

#[test]
fn only_the_places_in_files_that_were_read_can_still_hold_the_old_name() {
    let read = WorkspacePath::parse("src/Circle.java").expect("workspace path");
    let unread = WorkspacePath::parse("src/Mid.java").expect("workspace path");
    let candidate = Candidate {
        text: TEXT.to_owned().into(),
        digest: blake3::hash(TEXT.as_bytes()),
        occurrences: Vec::new(),
        bindings: Vec::new(),
        imports: Vec::new(),
        calls: BTreeMap::new(),
    };
    let candidates = BTreeMap::from([(read.clone(), candidate)]);
    let places = vec![
        (Ok(read.clone()), range(2, 18, 25)),
        (Ok(unread), range(0, 0, 3)),
        (Err("/jdk/src.zip".to_owned()), range(0, 0, 3)),
    ];

    let named = spelling_files(places, &candidates);

    assert_eq!(
        named,
        BTreeMap::from([(read, (TEXT, vec![range(2, 18, 25)]))])
    );
}

#[test]
fn an_occurrence_is_asked_about_at_the_range_a_language_server_counts() {
    let call = TEXT.rfind("getSize").expect("a call");
    let at = crate::workspace::occurrence_at(TEXT, call, call + "getSize".len()).expect("one line");
    assert_eq!(range_of(&at, TEXT), range(3, 15, 22));

    let wide = "// \u{1F600} é getSize";
    let at = crate::workspace::occurrence_at(wide, wide.len() - 7, wide.len()).expect("one line");
    assert_eq!(range_of(&at, wide), range(0, 8, 15));
}

fn span(file: &str, line: u32) -> EditRange {
    let at = |column| code_contract::Position {
        line: std::num::NonZeroU32::new(line).expect("a line"),
        column: std::num::NonZeroU32::new(column).expect("a column"),
    };
    EditRange::new(
        WorkspacePath::parse(file).expect("workspace path"),
        at(5),
        at(12),
    )
    .expect("a range")
}

#[test]
fn a_use_or_override_of_a_renamed_name_is_renamed_until_nothing_more_links() {
    let declaration = span("Sized.java", 3);
    let overriding = span("Circle.java", 9);
    let call = span("CircleTest.java", 20);
    let other = span("Region.java", 4);
    let linked = vec![
        (call.clone(), vec![overriding.clone()]),
        (
            overriding.clone(),
            vec![overriding.clone(), declaration.clone()],
        ),
        (span("Other.java", 7), vec![other.clone()]),
        (other.clone(), vec![other]),
    ];

    let added = closed_over_links(
        BTreeMap::new(),
        BTreeSet::from([declaration]),
        linked,
        "getMeasure",
    );

    let renamed: Vec<String> = added
        .values()
        .flatten()
        .map(|edit| format!("{} {}", edit.span, edit.new_text))
        .collect();
    assert_eq!(
        renamed,
        [
            format!("{overriding} getMeasure"),
            format!("{call} getMeasure")
        ]
    );
}
