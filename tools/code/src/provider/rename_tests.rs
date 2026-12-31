use lsp_types::WorkspaceEdit;
use serde_json::json;

use super::{Failure, edits_and_renames, edits_by_uri, of_a_rename, placed_in, python_literal_gaps, rename_in_type_strings};
use crate::session::{FailureKind, NoAnswer};
use crate::workspace::{Candidate, occurrence_at};
use code_contract::{ChangeRefusal, Gap, Refusal, WorkspacePath};
use std::collections::BTreeMap;

fn edit(operations: &serde_json::Value) -> WorkspaceEdit {
    serde_json::from_value(json!({ "documentChanges": operations.clone() })).expect("a workspace edit")
}

fn text_edit(uri: &str) -> serde_json::Value {
    json!({ "textDocument": { "uri": uri, "version": null }, "edits": [{ "range": { "start": { "line": 0, "character": 6 }, "end": { "line": 0, "character": 9 } }, "newText": "B" }] })
}

#[test]
fn python_strings_are_gaps_except_pytest_parameter_ids_and_prose() {
    let file = WorkspacePath::parse("tests/test_signals.py").expect("workspace path");
    let text = "\"\"\"email_confirmed is the old name.\"\"\"\npatch(\"allauth.account.signals.email_confirmed\")\npytest.param(lambda: None, id=\"email_confirmed\")\nregister(\"email_confirmed\")\n";
    let candidates = BTreeMap::from([(file.clone(), mentions(text, "email_confirmed"))]);

    let gaps = python_literal_gaps(&candidates, &BTreeMap::new(), false)
        .unwrap_or_else(|_| panic!("valid Python source has literal locations"));

    assert_eq!(gaps.len(), 1);
    assert!(
        matches!(
            &gaps[0],
            Gap::NoVerdict { file: gap_file, at, reason, .. }
                if gap_file == &file && at.len() == 2
                    && at.iter().map(|position| position.line.get()).collect::<Vec<_>>() == [2, 4]
                    && reason.contains("string may name this symbol at runtime")
        ),
        "unexpected gaps: {gaps:#?}"
    );
}

/// Each occurrence of `name` in `text`, as a candidate that holds no code occurrence.
fn mentions(text: &str, name: &str) -> Candidate {
    let occurrences = text
        .match_indices(name)
        .map(|(start, spelling)| {
            let mut occurrence = occurrence_at(text, start, start + spelling.len()).expect("place");
            occurrence.is_code = false;
            occurrence
        })
        .collect();
    Candidate {
        text: text.to_owned().into(),
        digest: blake3::hash(text.as_bytes()),
        occurrences,
        bindings: Vec::new(),
        imports: Vec::new(),
        calls: BTreeMap::new(),
    }
}

#[test]
fn a_name_in_the_string_of_a_type_is_renamed_only_where_the_symbol_was() {
    let renamed = WorkspacePath::parse("a.py").expect("workspace path");
    let other = WorkspacePath::parse("b.py").expect("workspace path");
    let text = [
        r#"t.cast("list[Item]", x)"#,
        r#"T = TypeVar("T", bound="Item")"#,
        r#"cast("other.Item", x)"#,
        r#"cast(str, "Item")"#,
        r#"cast("Literal['Item']", x)"#,
        r#"TypeVar("Item")"#,
        r#"patch("Item")"#,
    ]
    .join("\n");
    let candidates = BTreeMap::from([
        (renamed.clone(), mentions(&text, "Item")),
        (other.clone(), mentions(&text, "Item")),
    ]);
    let mut edits = BTreeMap::from([(renamed.clone(), Vec::new())]);

    assert!(rename_in_type_strings(&candidates, &mut edits, "Entry").is_ok());

    let lines: Vec<u32> = edits[&renamed]
        .iter()
        .map(|edit| edit.span.start().line.get())
        .collect();
    assert_eq!(lines, [1, 2]);
    assert!(
        !edits.contains_key(&other),
        "a file the server did not edit"
    );
}

#[test]
fn a_rename_of_a_class_file_is_kept_beside_its_text_edits() {
    let operations = json!([
        text_edit("file:///w/A.java"),
        { "kind": "rename", "oldUri": "file:///w/A.java", "newUri": "file:///w/B.java" },
    ]);
    let Ok((by_uri, renames)) = edits_and_renames(edit(&operations)) else {
        panic!("a text edit and a rename are both read");
    };
    assert_eq!(by_uri.len(), 1);
    let named: Vec<(&str, &str)> = renames
        .iter()
        .map(|(from, to)| (from.as_str(), to.as_str()))
        .collect();
    assert_eq!(named, [("file:///w/A.java", "file:///w/B.java")]);
}

#[test]
fn a_created_or_deleted_file_is_refused_and_a_rename_where_none_is_planned_too() {
    let created = json!([{ "kind": "create", "uri": "file:///w/C.java" }]);
    assert!(edits_and_renames(edit(&created)).is_err());
    let renamed = json!([{ "kind": "rename", "oldUri": "file:///w/A.java", "newUri": "file:///w/B.java" }]);
    assert!(
        edits_by_uri(edit(&renamed)).is_err(),
        "a code action or a file move plans no rename of its own"
    );
}

#[test]
fn a_declined_rename_is_a_refused_change_and_a_failed_server_stays_a_failure() {
    let ended = |kind| of_a_rename(NoAnswer::Failed(kind, "it would break Speaker".to_owned()));
    assert!(matches!(
        ended(FailureKind::Declined),
        Failure::Refused(Refusal::ChangeRefused { why: ChangeRefusal::RenameDeclined { reason } })
            if reason == "it would break Speaker"
    ));
    assert!(matches!(
        ended(FailureKind::Permanent),
        Failure::Refused(Refusal::ProviderFailed { .. })
    ));
}

#[test]
fn an_edit_past_the_end_of_its_line_is_placed_at_the_end_and_one_past_the_text_is_refused() {
    let file = WorkspacePath::parse("a.rb").expect("a path");
    let insert = |line| lsp_types::TextEdit {
        range: lsp_types::Range::new(
            lsp_types::Position::new(line, 8),
            lsp_types::Position::new(line, 8),
        ),
        new_text: "x".to_owned(),
    };
    let placed =
        placed_in(&file, "one\n\nthree\n", vec![insert(1)]).unwrap_or_else(|_| panic!("the empty line holds the edit"));
    let at = placed[0].span.start();
    assert_eq!((at.line.get(), at.column.get()), (2, 1));
    assert!(placed_in(&file, "one\n", vec![insert(9)]).is_err());
}
