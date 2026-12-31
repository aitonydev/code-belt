//! `change rewrite` on the Rust fixture: a plan that writes nothing and lists each edit, an apply that
//! changes only the matched bytes and passes the check, a rewrite that breaks the check and is put
//! back by `change recover`, and a plan that `change apply` refuses once its file changed.

use std::path::Path;

use serde_json::Value;

use super::{apply_request, assert_check_output, assert_failed_check, call, digests, edits, receipts};
use crate::asking::text;
use crate::keys::make_fixture;

/// One `change rewrite` of the fixture of `language`, with a JSON answer: planned, or applied with `more`.
pub(super) fn rewrite_in(
    language: &str,
    root: &Path,
    state: &Path,
    pattern: &str,
    replacement: &str,
    more: &[&str],
) -> (Option<i32>, Value) {
    let mut arguments = vec![
        "change",
        "rewrite",
        "--language",
        language,
        "--pattern",
        pattern,
        "--replacement",
        replacement,
    ];
    arguments.extend(more);
    arguments.push("--json");
    let output = call(root, state, &arguments, None, &[]);
    answer_of(&output)
}

/// The exit status and the JSON answer of one call of `code-belt`.
pub(super) fn answer_of(output: &std::process::Output) -> (Option<i32>, Value) {
    let answer = serde_json::from_slice(&output.stdout).expect("one line of JSON");
    (output.status.code(), answer)
}

/// One `change rewrite` of the Rust fixture, with a JSON answer: planned, or applied with `more`.
pub(super) fn rewrite(root: &Path, state: &Path, pattern: &str, replacement: &str, more: &[&str]) -> (Option<i32>, Value) {
    rewrite_in("rust", root, state, pattern, replacement, more)
}

/// Whether the receipt `id` of `state` keeps its manifest, so that its change can be recovered.
pub(super) fn receipt_is_kept(state: &Path, id: &str) -> bool {
    receipts(state).join(id).join("manifest.json").is_file()
}

/// `change recover` of the receipt that an applied rewrite gave: its exit status and its JSON answer.
pub(super) fn recover_applied(root: &Path, state: &Path, applied: &Value) -> (Option<i32>, Value) {
    let receipt = text(&applied["value"]["done"]["recovery"]["receipt"]);
    let arguments = ["change", "recover", receipt, "--json"];
    let output = call(root, state, &arguments, None, &[]);
    answer_of(&output)
}

/// The source of the fixture's `src/lib.rs`.
pub(super) fn lib(root: &Path) -> String {
    std::fs::read_to_string(root.join("src/lib.rs")).expect("the source of the fixture")
}

/// The fixture's one call of `helper`, at 8:5 to 8:17 of `src/lib.rs`, rewritten by `helper($ARG + 0)`.
const PLANNED: [&str; 1] = ["src/lib.rs:8:5-17=helper(side + 0)"];

#[test]
fn a_rewrite_is_planned_with_each_edit_and_writes_nothing() {
    let root = make_fixture("rust");
    let state = tempfile::tempdir().expect("a state folder");
    let before = digests(root.path());
    let (code, planned) = rewrite(
        root.path(),
        state.path(),
        "helper($ARG)",
        "helper($ARG + 0)",
        &[],
    );
    assert_eq!(code, Some(0), "{planned}");
    assert_eq!(planned["kind"], "answered", "{planned}");
    assert_eq!(planned["value"]["effected"], "planned", "{planned}");
    assert_eq!(edits(&planned["value"]["plan"]["edits"]), PLANNED);
    assert_eq!(
        planned["coverage"]["population"], 2,
        "two Rust files were searched"
    );
    assert_eq!(digests(root.path()), before, "a plan writes nothing");
    assert!(!receipts(state.path()).exists(), "a plan keeps no receipt");
}

#[test]
fn an_applied_rewrite_changes_only_the_matched_bytes_and_passes_the_check() {
    let root = make_fixture("rust");
    let state = tempfile::tempdir().expect("a state folder");
    let before = lib(root.path());
    let (code, applied) = rewrite(
        root.path(),
        state.path(),
        "helper($ARG)",
        "helper($ARG + 0)",
        &["--apply"],
    );
    assert_eq!(code, Some(0), "{applied}");
    assert_eq!(applied["value"]["effected"], "applied", "{applied}");
    assert_eq!(edits(&applied["value"]["done"]["edits"]), PLANNED);
    assert_eq!(
        applied["value"]["done"]["rewriteCounts"],
        serde_json::json!([
            {"rule": 0, "replacements": 1, "files": ["src/lib.rs"]}
        ])
    );
    assert_eq!(
        applied["value"]["done"]["verification"],
        serde_json::json!({ "kind": "passed", "by": "cargo check --offline --quiet --all-targets --message-format=json" })
    );
    let expected = before.replacen(
        "    helper(side) + shapes",
        "    helper(side + 0) + shapes",
        1,
    );
    assert_eq!(
        lib(root.path()),
        expected,
        "the file differs only inside the matched bytes"
    );
    let id = text(&applied["value"]["done"]["recovery"]["receipt"]);
    assert!(receipt_is_kept(state.path(), id));
}

#[test]
fn a_rewrite_that_breaks_the_check_is_incomplete_and_recover_puts_every_byte_back() {
    let root = make_fixture("rust");
    let state = tempfile::tempdir().expect("a state folder");
    let before = digests(root.path());
    let (code, applied) = rewrite(
        root.path(),
        state.path(),
        "helper($ARG)",
        "helper_renamed($ARG)",
        &["--apply"],
    );
    assert_failed_check(code, &applied);
    assert_check_output(&applied, "helper_renamed");
    assert!(
        lib(root.path()).contains("helper_renamed(side)"),
        "the edit stays in the file"
    );
    let (code, recovered) = recover_applied(root.path(), state.path(), &applied);
    assert_eq!(code, Some(0), "{recovered}");
    assert_eq!(recovered["kind"], "answered", "{recovered}");
    assert_eq!(
        digests(root.path()),
        before,
        "recovery puts back every byte"
    );
}

#[test]
fn a_rewrite_plan_that_its_file_outgrew_is_refused_by_apply_and_writes_nothing() {
    let root = make_fixture("rust");
    let state = tempfile::tempdir().expect("a state folder");
    let (_, planned) = rewrite(
        root.path(),
        state.path(),
        "helper($ARG)",
        "helper($ARG + 0)",
        &[],
    );
    let plan = planned["value"]["plan"].clone();
    let lib_path = root.path().join("src/lib.rs");
    let mut changed = lib(root.path());
    changed.push_str("\n// written after the plan\n");
    std::fs::write(&lib_path, &changed).expect("the edit after the plan");
    let (code, answer) = apply_request(
        root.path(),
        state.path(),
        &serde_json::json!({ "plan": plan }),
    );
    assert_eq!(code, Some(3), "{answer}");
    assert_eq!(answer["refusal"]["kind"], "snapshot_changed", "{answer}");
    assert_eq!(answer["refusal"]["file"], "src/lib.rs", "{answer}");
    assert_eq!(lib(root.path()), changed, "the edit after the plan is kept");
    assert!(
        !receipts(state.path()).exists(),
        "a refused plan keeps no receipt"
    );
}
