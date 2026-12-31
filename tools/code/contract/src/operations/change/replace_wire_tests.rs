//! The wire form of `change replace`: its request, its refusals and its plan.

use std::num::NonZeroU32;

use serde_json::{Value, json};

use super::plan::{ChangePlan, Edit, PlannedFile};
use super::refusal::ChangeRefusal;
use super::replace::{ChangeReplace, ReplacePlan, Replacement};
use crate::model::{EvidenceSource, Origin, Position, Provider, Selector, Span, SymbolName, WorkspacePath};

fn at(line: u32, column: u32) -> Position {
    Position { line: NonZeroU32::new(line).expect("a line from 1"), column: NonZeroU32::new(column).expect("a column from 1") }
}

fn span(line: u32, column: u32, end_line: u32, end_column: u32) -> Span {
    Span::new(
        WorkspacePath::parse("src/lib.rs").expect("a path"),
        at(line, column),
        at(end_line, end_column),
    )
    .expect("a span that ends after it starts")
}

/// A plan that edits the text of `src/lib.rs` and names no other change.
fn text_plan(edits: Vec<Edit>) -> ChangePlan {
    ChangePlan {
        rewrite_counts: Vec::new(),
        not_followed: Vec::new(),
        mentions: None,
        intent: None,
        edits,
        file_changes: Vec::new(),
        files: vec![PlannedFile { file: WorkspacePath::parse("src/lib.rs").expect("a path"), digest: "00".to_owned() }],
        snapshot: "snap".to_owned(),
        provider: Provider { name: "tree-sitter-rust".to_owned(), version: "0.24.2".to_owned() },
    }
}

#[test]
fn an_origin_rejects_empty_provider_identity_fields_on_the_wire() {
    let origin = Origin {
        source: EvidenceSource::Syntax,
        program: Provider { name: "rust-analyzer".to_owned(), version: "1.0.0".to_owned() },
    };
    let wire = serde_json::to_value(origin).expect("json");
    let mut empty_name = wire.clone();
    empty_name["program"]["name"] = json!("");
    assert!(serde_json::from_value::<Origin>(empty_name).is_err());
    let mut empty_version = wire;
    empty_version["program"]["version"] = json!("");
    assert!(serde_json::from_value::<Origin>(empty_version).is_err());
}

#[test]
fn a_request_has_this_form_on_the_wire_and_applies_only_when_asked() {
    let request = ChangeReplace {
        target: Selector::Symbol {
            file: WorkspacePath::parse("src/lib.rs").expect("a path"),
            name: SymbolName::new(vec!["helper".to_owned()]).expect("a name"),
            line: None,
        },
        text: "fn helper() {}".to_owned(),
        apply: false,
    };
    let wire = json!({
        "target": { "kind": "symbol", "file": "src/lib.rs", "name": ["helper"], "line": null },
        "text": "fn helper() {}",
        "apply": false,
    });
    assert_eq!(serde_json::to_value(&request).expect("json"), wire);
    assert_eq!(
        serde_json::from_value::<ChangeReplace>(wire.clone()).expect("reads back"),
        request
    );
    let without_apply: Value = json!({ "target": wire["target"], "text": "fn helper() {}" });
    let read: ChangeReplace = serde_json::from_value(without_apply).expect("a request");
    assert!(!read.apply, "a plan is the default");
    let unknown = json!({ "target": wire["target"], "text": "fn helper() {}", "force": true });
    assert!(serde_json::from_value::<ChangeReplace>(unknown).is_err());
}

#[test]
fn a_refusal_of_the_text_has_this_form_on_the_wire() {
    let declared = ChangeRefusal::ReplacementDeclarations { declared: vec!["a".to_owned(), "b".to_owned()] };
    assert_eq!(
        serde_json::to_value(&declared).expect("json"),
        json!({ "kind": "replacement_declarations", "declared": ["a", "b"] })
    );
    assert_eq!(
        serde_json::to_value(ChangeRefusal::ReplacementEmpty {}).expect("json"),
        json!({ "kind": "replacement_empty" })
    );
}

#[test]
fn a_plan_names_the_span_it_removes_and_the_span_the_new_text_takes() {
    let plan = ReplacePlan {
        replacement: Replacement { old: span(11, 1, 14, 2), new: span(11, 1, 13, 2) },
        change: text_plan(vec![Edit {
            span: span(11, 1, 14, 2).into(),
            new_text: "fn helper() {}".to_owned(),
        }]),
    };
    let wire = serde_json::to_value(&plan).expect("json");
    assert_eq!(
        wire["replacement"]["old"]["start"],
        json!({ "line": 11, "column": 1 })
    );
    assert_eq!(
        wire["replacement"]["old"]["end"],
        json!({ "line": 14, "column": 2 })
    );
    assert_eq!(
        wire["replacement"]["new"]["end"],
        json!({ "line": 13, "column": 2 })
    );
    assert_eq!(wire["change"]["edits"][0]["newText"], "fn helper() {}");
    assert_eq!(
        serde_json::from_value::<ReplacePlan>(wire).expect("reads back"),
        plan
    );
}

#[test]
fn an_older_plan_without_file_changes_reads_as_a_text_only_plan() {
    let mut wire = serde_json::to_value(text_plan(Vec::new())).expect("json");
    wire.as_object_mut()
        .expect("plan object")
        .remove("fileChanges");
    let plan: ChangePlan = serde_json::from_value(wire).expect("old text-only plan");
    assert_eq!(plan.file_changes, []);
}
