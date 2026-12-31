//! Unused and reach compare their finding lists, not their selected inputs.

use serde_json::{Value, json};

use crate::asking::list;
use crate::graph::answer;
use crate::keys::{make_fixture, workspace};

use super::expecting;

fn unused_project() -> tempfile::TempDir {
    workspace(
        &[
            (
                "package.json",
                r#"{"name":"expectation-proof","private":true,"scripts":{"test":"bun test"}}"#,
            ),
            (
                "src/entry.test.ts",
                "import { test } from 'bun:test'; test('entry', () => {});\n",
            ),
        ],
        false,
    )
}

fn reach_project() -> tempfile::TempDir {
    let root = make_fixture("admission-no-declarations");
    std::fs::create_dir(root.path().join("node_modules")).expect("installed packages");
    root
}

fn assert_no_dependents(found: &Value) {
    assert_eq!(found["kind"], "answered", "{found}");
    assert_eq!(found["coverage"]["population"], 1);
    assert_eq!(found["value"]["reached"], json!([]));
}

#[test]
fn ordinary_unused_keeps_an_empty_supported_scope_answered() {
    let root = unused_project();
    let found = answer(root.path(), &["unused", "src", "--json"], 0);
    assert_eq!(found["kind"], "answered", "{found}");
    assert_eq!(found["coverage"]["population"], 1);
    assert_eq!(found["value"]["unused"], json!([]));
}

#[test]
fn unused_none_requires_both_declaration_and_file_lists_to_be_empty() {
    let root = unused_project();
    let found = expecting(root.path(), &["unused", "src"], 0);
    assert_eq!(found["kind"], "answered", "{found}");
    assert_eq!(found["coverage"]["population"], 1);
    assert_eq!(found["value"]["unused"], json!([]));
    assert_eq!(found["value"]["unusedFiles"], json!([]));
}

#[test]
fn unused_none_is_unmet_when_an_orphan_declaration_and_file_remain() {
    let root = unused_project();
    std::fs::write(
        root.path().join("src/orphan.ts"),
        "export const orphan = 2;\n",
    )
    .expect("an independent unused file");
    let ordinary = answer(root.path(), &["unused", "src", "--json"], 0);
    assert_eq!(list(&ordinary["value"]["unused"]).len(), 1, "{ordinary}");
    let found = expecting(root.path(), &["unused", "src"], 1);
    assert_eq!(found, ordinary);
    assert_eq!(found["value"]["unusedFiles"][0]["file"], "src/orphan.ts");
}

#[test]
fn ordinary_reach_keeps_no_dependents_answered() {
    let root = reach_project();
    let found = answer(
        root.path(),
        &["reach", "--file", "src/empty.ts", "--json"],
        0,
    );
    assert_no_dependents(&found);
}

#[test]
fn reach_none_is_met_when_an_examined_input_has_no_dependents() {
    let root = reach_project();
    let found = expecting(root.path(), &["reach", "--file", "src/empty.ts"], 0);
    assert_no_dependents(&found);
}

#[test]
fn reach_none_is_unmet_and_preserves_the_dependent_file() {
    let root = reach_project();
    std::fs::write(root.path().join("src/consumer.ts"), "import './empty';\n").expect("a module dependency");
    let ordinary = answer(
        root.path(),
        &["reach", "--file", "src/empty.ts", "--json"],
        0,
    );
    assert_eq!(list(&ordinary["value"]["reached"]).len(), 1, "{ordinary}");
    let found = expecting(root.path(), &["reach", "--file", "src/empty.ts"], 1);
    assert_eq!(found, ordinary);
    assert_eq!(
        found["value"]["reached"][0]["via"]["from"]["file"],
        "src/consumer.ts"
    );
}
