//! `change replace` on the Rust and TypeScript fixtures: a plan that writes nothing, an apply that
//! changes only the bytes of the declaration's node, the doc comment that a replacement brings
//! replacing the one it takes, a broken caller that leaves an incomplete change, and `change
//! recover` that puts back every byte. The refusals are in `replace_refusals.rs`.

use std::path::Path;

use serde_json::{Value, json};

use super::{call, call_with_input, digests, receipts};
use crate::asking::{list, text};
use crate::keys::make_fixture;

/// `helper` of the Rust fixture, with its doc comment: lines 11 to 14 of `src/lib.rs`.
const HELPER: &str = "/// Used by `total`.\nfn helper(side: u32) -> u32 {\n    side + 2\n}";

/// One `change replace` of `symbol`, with `new_text` on standard input: planned, or applied when
/// `apply` is set.
pub(super) fn replace(root: &Path, state: &Path, symbol: &str, new_text: &[u8], apply: bool) -> (Option<i32>, Value) {
    let mut arguments = vec!["change", "replace", symbol, "--with", "-"];
    if apply {
        arguments.push("--apply");
    }
    arguments.push("--json");
    let output = call_with_input(root, state, &arguments, Some(new_text), &[]);
    let answer = serde_json::from_slice(&output.stdout).expect("one line of JSON");
    (output.status.code(), answer)
}

/// `line:column-line:column` of a span of the answer.
pub(super) fn at(span: &Value) -> String {
    format!(
        "{}:{}-{}:{}",
        span["start"]["line"], span["start"]["column"], span["end"]["line"], span["end"]["column"]
    )
}

/// The byte of a line and a column, counted from 1. The fixtures are ASCII, so a column is a byte.
fn offset(text: &str, line: usize, column: usize) -> usize {
    let start: usize = text
        .split_inclusive('\n')
        .take(line - 1)
        .map(str::len)
        .sum();
    start + column - 1
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).expect("a file of the fixture")
}

/// The verification of an applied replacement: under the change it wrote.
fn verification(answer: &Value) -> &Value {
    &answer["value"]["done"]["change"]["verification"]
}

/// The receipt that `change recover` puts back for an applied replacement.
fn receipt(answer: &Value) -> String {
    text(&answer["value"]["done"]["change"]["recovery"]["receipt"]).to_owned()
}

/// Runs `tsc --build` in the copy of a project, so that its references have the declaration files
/// that the check of a dependant reads. Code Belt emits no build artifacts, so the test makes them.
fn build_project(root: &Path, project: &str) {
    let output = std::process::Command::new("tsc")
        .args(["--build", project])
        .current_dir(root)
        .env("PATH", crate::asking::path_with_tsrs())
        .output()
        .expect("tsc runs");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stdout)
    );
}

#[test]
fn a_declaration_replaced_by_its_own_text_is_no_change() {
    let root = make_fixture("rust");
    let state = tempfile::tempdir().expect("a state folder");
    let before = digests(root.path());
    let (status, answer) = replace(
        root.path(),
        state.path(),
        "src/lib.rs#helper",
        HELPER.replace("+ 2", "+ 1").as_bytes(),
        true,
    );
    assert_eq!(status, Some(0), "{answer}");
    assert_eq!(answer["value"]["effected"], "planned", "{answer}");
    assert_eq!(
        answer["value"]["plan"]["change"]["edits"],
        json!([]),
        "{answer}"
    );
    assert_eq!(digests(root.path()), before);
    assert!(!receipts(state.path()).exists(), "nothing to undo");
}

#[test]
fn a_replacement_is_planned_over_the_declaration_and_its_doc_comment_and_writes_nothing() {
    let root = make_fixture("rust");
    let state = tempfile::tempdir().expect("a state folder");
    let before = digests(root.path());
    let (code, planned) = replace(
        root.path(),
        state.path(),
        "src/lib.rs#helper",
        HELPER.as_bytes(),
        false,
    );
    assert_eq!(code, Some(0), "{planned}");
    assert_eq!(planned["value"]["effected"], "planned", "{planned}");
    let replacement = &planned["value"]["plan"]["replacement"];
    assert_eq!(
        at(&replacement["old"]),
        "11:1-14:2",
        "the doc comment is in the old span"
    );
    assert_eq!(at(&replacement["new"]), "11:1-14:2");
    assert_eq!(list(&planned["value"]["plan"]["change"]["edits"]).len(), 1);
    assert_eq!(digests(root.path()), before, "a plan writes nothing");
    assert!(!receipts(state.path()).exists(), "a plan keeps no receipt");
}

#[test]
fn a_replacement_applies_and_changes_only_the_bytes_of_its_node() {
    let root = make_fixture("rust");
    let state = tempfile::tempdir().expect("a state folder");
    let lib = root.path().join("src/lib.rs");
    let before = read(&lib);
    let (code, applied) = replace(
        root.path(),
        state.path(),
        "src/lib.rs#helper",
        HELPER.as_bytes(),
        true,
    );
    assert_eq!(code, Some(0), "{applied}");
    assert_eq!(applied["value"]["effected"], "applied", "{applied}");
    assert_eq!(
        verification(&applied),
        &json!({ "kind": "passed", "by": "cargo check --offline --quiet --all-targets --message-format=json" })
    );
    let (start, end) = (offset(&before, 11, 1), offset(&before, 14, 2));
    let expected = format!("{}{HELPER}{}", &before[..start], &before[end..]);
    assert_eq!(
        read(&lib),
        expected,
        "the file differs only inside the old span"
    );
}

#[test]
fn a_replacement_with_its_own_doc_comment_leaves_exactly_one_doc_comment() {
    let root = make_fixture("rust");
    let state = tempfile::tempdir().expect("a state folder");
    let new_text = "/// Replaced.\nfn helper(side: u32) -> u32 { side + 3 }";
    let (code, applied) = replace(
        root.path(),
        state.path(),
        "src/lib.rs#helper",
        new_text.as_bytes(),
        true,
    );
    assert_eq!(code, Some(0), "{applied}");
    let after = read(&root.path().join("src/lib.rs"));
    assert_eq!(
        after.matches("Used by `total`").count(),
        0,
        "the old doc comment is gone"
    );
    assert_eq!(after.matches("/// Replaced.").count(), 1);
    assert!(after.contains("/// Replaced.\nfn helper(side: u32) -> u32 { side + 3 }\n"));
    assert!(
        after.contains("/// The entry of the crate"),
        "the doc comment of another item stays"
    );
}

#[test]
fn a_replacement_that_breaks_a_caller_is_incomplete_and_recover_puts_back_every_byte() {
    let root = make_fixture("rust");
    let state = tempfile::tempdir().expect("a state folder");
    let before = digests(root.path());
    let arity = "fn helper(side: u32, extra: u32) -> u32 {\n    side + extra\n}";
    let (code, answer) = replace(
        root.path(),
        state.path(),
        "src/lib.rs#helper",
        arity.as_bytes(),
        true,
    );
    assert_eq!(code, Some(2), "{answer}");
    assert_eq!(answer["kind"], "incomplete", "{answer}");
    assert_eq!(verification(&answer)["kind"], "failed", "{answer}");
    assert!(
        text(&verification(&answer)["output"]).contains("E0061"),
        "the check's output names the broken call: {answer}"
    );
    assert_ne!(
        digests(root.path()),
        before,
        "the edit stays in the files until recover"
    );
    let id = receipt(&answer);
    let output = call(
        root.path(),
        state.path(),
        &["change", "recover", &id, "--json"],
        None,
        &[],
    );
    assert_eq!(
        output.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&output.stdout)
    );
    assert_eq!(digests(root.path()), before, "recover puts back every byte");
}

#[test]
fn a_typescript_declaration_is_replaced_and_its_project_checks_the_result() {
    let root = make_fixture("typescript");
    build_project(root.path(), "packages/core");
    let state = tempfile::tempdir().expect("a state folder");
    let file = root.path().join("packages/core/src/lazy.ts");
    let before = read(&file);
    let new_text = "export function lazyThing(): string {\n  return 'lazier';\n}";
    let (code, applied) = replace(
        root.path(),
        state.path(),
        "packages/core/src/lazy.ts#lazyThing",
        new_text.as_bytes(),
        true,
    );
    // The fixture's unowned script imports other modules, never `lazy.ts`, so it limits nothing.
    assert_eq!(code, Some(0), "{applied}");
    assert_eq!(verification(&applied)["kind"], "passed", "{applied}");
    assert!(applied["coverage"].get("gaps").is_none(), "{applied}");
    let (start, end) = (offset(&before, 1, 1), offset(&before, 3, 2));
    assert_eq!(
        read(&file),
        format!("{}{new_text}{}", &before[..start], &before[end..])
    );
}

#[test]
fn a_method_of_a_rust_type_is_replaced_by_its_node_and_checked() {
    let root = make_fixture("rust-constructs");
    let state = tempfile::tempdir().expect("a state folder");
    let shapes = root.path().join("src/shapes.rs");
    let before = read(&shapes);
    let new_text = "pub fn diagonal(&self) -> u32 {\n        self.side * 142 / 100\n    }";
    let (code, applied) = replace(
        root.path(),
        state.path(),
        "src/shapes.rs#Square.diagonal",
        new_text.as_bytes(),
        true,
    );
    assert_eq!(code, Some(0), "{applied}");
    assert_eq!(verification(&applied)["kind"], "passed", "{applied}");
    assert_eq!(
        at(&applied["value"]["done"]["replacement"]["old"]),
        "23:5-25:6"
    );
    let (start, end) = (offset(&before, 23, 5), offset(&before, 25, 6));
    assert_eq!(
        read(&shapes),
        format!("{}{new_text}{}", &before[..start], &before[end..])
    );
}
