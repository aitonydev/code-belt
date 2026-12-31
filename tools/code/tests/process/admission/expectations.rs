//! An empty-result expectation requires live, complete evidence of a nonzero population.

use std::path::Path;

use serde_json::{Value, json};

use crate::asking::{code, list};
use crate::graph::answer;
use crate::keys::workspace;

#[path = "expectations/lists.rs"]
mod lists;
#[path = "expectations/other.rs"]
mod other;
#[path = "expectations/request.rs"]
mod request;

fn finding() -> tempfile::TempDir {
    workspace(&[("src/main.ts", "export const needle = 1;\n")], false)
}

fn expecting(root: &Path, words: &[&str], exit: i32) -> Value {
    let mut words = words.to_vec();
    words.extend(["--expect", "none", "--json"]);
    answer(root, &words, exit)
}

#[test]
fn ordinary_name_search_keeps_empty_and_nonempty_lists_answered() {
    let root = finding();
    for (name, expected) in [("missing", json!([])), ("needle", json!(["needle"]))] {
        let found = answer(root.path(), &["find", name, "--json"], 0);
        assert_eq!(found["kind"], "answered", "{found}");
        assert_eq!(found["coverage"]["population"], 1, "{found}");
        let names: Vec<_> = list(&found["value"]["found"])
            .iter()
            .map(|item| item["name"][0].clone())
            .collect();
        assert_eq!(json!(names), expected, "{found}");
    }
}

#[test]
fn an_empty_live_name_list_meets_none_after_one_file_is_examined() {
    let root = finding();
    let found = expecting(root.path(), &["find", "missing"], 0);
    assert_eq!(found["kind"], "answered", "{found}");
    assert_eq!(found["coverage"]["population"], 1, "{found}");
    assert_eq!(found["value"], json!({"kind":"names","found":[]}));
}

#[test]
fn a_nonempty_live_name_list_is_unmet_and_keeps_its_answer() {
    let root = finding();
    let ordinary = answer(root.path(), &["find", "needle", "--json"], 0);
    let found = expecting(root.path(), &["find", "needle"], 1);
    assert_eq!(found, ordinary);
    assert_eq!(list(&found["value"]["found"]).len(), 1);
    assert_eq!(found["value"]["found"][0]["name"], json!(["needle"]));
}

#[test]
fn an_incomplete_empty_list_never_meets_none() {
    let root = workspace(
        &[
            ("src/main.ts", "export const needle = 1;\n"),
            ("src/Entry.kt", "class Entry\n"),
        ],
        false,
    );
    let ordinary = answer(root.path(), &["find", "missing", "--json"], 2);
    assert_eq!(ordinary["value"]["found"], json!([]));
    let found = expecting(root.path(), &["find", "missing"], 2);
    assert_eq!(found, ordinary);
    assert_eq!(found["coverage"]["population"], 1);
    assert_eq!(
        found["coverage"]["gaps"],
        json!([{
            "kind":"unread_language","file":"src/Entry.kt","language":"kt"
        }])
    );
}

#[test]
fn zero_examined_inputs_refuse_instead_of_meeting_none() {
    let root = tempfile::tempdir().expect("an empty workspace");
    let found = expecting(root.path(), &["find", "missing"], 3);
    assert_eq!(found["kind"], "refused", "{found}");
    assert_eq!(found["refusal"]["kind"], "workspace_not_read");
}

#[test]
fn a_missing_python_provider_never_meets_none() {
    let root = crate::keys::make_fixture("admission-python");
    let output = crate::asking::command()
        .args([
            "find",
            "--at",
            "target.py:1:10",
            "--expect",
            "none",
            "--json",
            "--workspace",
        ])
        .arg(root.path())
        .env_remove("CODE_BELT_BASEDPYRIGHT_DIR")
        .env("XDG_DATA_HOME", root.path().join("no-programs"))
        .output()
        .expect("ask without the Python provider");
    assert_eq!(output.status.code(), Some(4), "{output:?}");
    let found: Value = serde_json::from_slice(&output.stdout).expect("one JSON outcome");
    assert_eq!(found["kind"], "unavailable", "{found}");
    assert_eq!(
        found["missing"]["what"],
        "the pinned basedpyright 1.40.3 Python language server and Node runtime"
    );
}

#[test]
fn an_unknown_expectation_is_a_usage_error_before_workspace_admission() {
    let root = tempfile::tempdir().expect("a parent for a missing workspace");
    let output = code(
        &root.path().join("absent"),
        &["find", "missing", "--expect", "some", "--json"],
    );
    assert_eq!(output.status.code(), Some(64), "{output:?}");
    assert!(output.stdout.is_empty(), "{output:?}");
    let diagnostic = String::from_utf8_lossy(&output.stderr);
    assert!(
        diagnostic.contains("invalid value") && diagnostic.contains("--expect"),
        "{diagnostic}"
    );
}
