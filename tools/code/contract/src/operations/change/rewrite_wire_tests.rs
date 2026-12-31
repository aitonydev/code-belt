//! The wire form of `change rewrite`: its request, the refusals of its template and its overlap, and
//! the gap of a search.

use serde_json::{Value, json};

use super::refusal::ChangeRefusal;
use super::rewrite::ChangeRewrite;
use super::settle::ChangeGap;
use crate::model::{Gap, WorkspacePath};

fn pattern() -> Value {
    json!({ "language": "rust", "text": "helper($ARG)", "requires": [] })
}

#[test]
fn a_request_has_this_form_on_the_wire_and_plans_unless_it_is_asked_to_apply() {
    let wire = json!({
        "pattern": pattern(),
        "replacement": "helper($ARG + 0)",
        "scope": "src",
        "apply": true,
    });
    let request: ChangeRewrite = serde_json::from_value(wire.clone()).expect("a request");
    assert!(request.apply);
    assert_eq!(serde_json::to_value(&request).expect("json"), wire);
    let planned: ChangeRewrite = serde_json::from_value(json!({
        "pattern": pattern(),
        "replacement": "helper($ARG + 0)",
    }))
    .expect("a request");
    assert!(!planned.apply, "a plan is the default");
    assert_eq!(planned.scope, None);
    let unknown = json!({ "pattern": pattern(), "replacement": "x", "force": true });
    assert!(serde_json::from_value::<ChangeRewrite>(unknown).is_err());
}

#[test]
fn a_pattern_that_is_not_admitted_is_refused_on_the_wire() {
    let empty = json!({ "pattern": { "language": "rust", "text": "  " }, "replacement": "x" });
    assert!(serde_json::from_value::<ChangeRewrite>(empty).is_err());
}

#[test]
fn a_refusal_of_the_template_and_the_matches_has_this_form_on_the_wire() {
    let unknown = ChangeRefusal::RewriteUnknownCapture { capture: "NOPE".to_owned() };
    assert_eq!(
        serde_json::to_value(&unknown).expect("json"),
        json!({ "kind": "rewrite_unknown_capture", "capture": "NOPE" })
    );
    let overlap: ChangeRefusal = serde_json::from_value(json!({
        "kind": "rewrite_overlap",
        "first": {
            "file": "src/lib.rs",
            "start": { "line": 8, "column": 5 },
            "end": { "line": 8, "column": 17 },
        },
        "second": {
            "file": "src/lib.rs",
            "start": { "line": 8, "column": 9 },
            "end": { "line": 8, "column": 16 },
        },
    }))
    .expect("an overlap refusal of the wire");
    let wire = serde_json::to_value(&overlap).expect("json");
    assert_eq!(wire["kind"], "rewrite_overlap");
    assert_eq!(wire["second"]["start"]["column"], 9);
    let not_parsed = ChangeRefusal::RewrittenNotParsed { file: WorkspacePath::parse("src/lib.rs").expect("a path") };
    assert_eq!(
        serde_json::to_value(&not_parsed).expect("json"),
        json!({ "kind": "rewritten_not_parsed", "file": "src/lib.rs" })
    );
}

#[test]
fn a_search_gap_keeps_the_gap_it_came_from() {
    let gap = ChangeGap::Search {
        gap: Gap::UnreadableFile { file: WorkspacePath::parse("src/bad.rs").expect("a path"), reason: "not UTF-8".to_owned() },
    };
    assert_eq!(
        serde_json::to_value(&gap).expect("json"),
        json!({
            "kind": "search",
            "gap": { "kind": "unreadable_file", "file": "src/bad.rs", "reason": "not UTF-8" },
        })
    );
}
