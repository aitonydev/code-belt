//! `show --hierarchy` through the built executable, on the servers that Code Belt pins. Neither server
//! offers the type hierarchy in its answer to the first request, so the answer is incomplete: it
//! has no hierarchy, and its gap names the provider and the capability. A test fails when its
//! server is missing.

use serde_json::{Value, json};

use crate::asking::{code, path_with_tsrs};
use crate::keys::make_fixture;

/// The one outcome of `show <target> --hierarchy --json`, with the exit code it ended with.
fn ask(root: &std::path::Path, target: &str) -> (Option<i32>, Value) {
    let output = code(root, &["show", target, "--hierarchy", "--json"]);
    let outcome = serde_json::from_slice(&output.stdout).expect("one outcome of the operation, on standard output");
    (output.status.code(), outcome)
}

#[test]
fn rust_analyzer_does_not_offer_the_hierarchy_so_the_answer_is_incomplete_and_names_it() {
    let root = make_fixture("rust");
    let (exit, outcome) = ask(root.path(), "src/shapes.rs#Square");
    assert_eq!(outcome["kind"], "incomplete", "{outcome}");
    assert_eq!(exit, Some(2), "an incomplete answer exits 2");
    assert_eq!(outcome["value"]["kind"], "hierarchy", "{outcome}");
    assert_eq!(outcome["value"]["symbol"], json!(["Square"]), "{outcome}");
    assert!(
        outcome["value"]["hierarchy"].is_null(),
        "no list is given for a hierarchy the server did not give: {outcome}"
    );
    assert_eq!(
        outcome["coverage"]["gaps"],
        json!([{
            "kind": "capability_unavailable",
            "provider": "rust-analyzer",
            "capability": "the type hierarchy",
            "reason": "its answer to initialize has no typeHierarchyProvider",
        }]),
        "{outcome}"
    );
}

#[test]
fn tsrs_does_not_offer_the_hierarchy_so_the_answer_is_incomplete_and_names_it() {
    let root = make_fixture("typescript");
    let output = crate::asking::command()
        .args([
            "show",
            "packages/core/src/unused.ts#deadExport",
            "--hierarchy",
            "--json",
        ])
        .current_dir(root.path())
        .env("PATH", path_with_tsrs())
        .output()
        .expect("Code Belt starts");
    let outcome: Value = serde_json::from_slice(&output.stdout).expect("one outcome of the operation, on standard output");
    assert_eq!(outcome["kind"], "incomplete", "{outcome}");
    assert_eq!(output.status.code(), Some(2));
    assert!(outcome["value"]["hierarchy"].is_null(), "{outcome}");
    assert_eq!(
        outcome["coverage"]["gaps"][0]["provider"], "tsrs",
        "{outcome}"
    );
    assert_eq!(
        outcome["coverage"]["gaps"][0]["capability"], "the type hierarchy",
        "{outcome}"
    );
}
