//! Native YAML rules through the actual CLI, including refusal and stored-plan readmission.

use super::{apply_request, call, digests};
use serde_json::{Value, json};
use std::path::Path;

fn run(root: &Path, state: &Path, more: &[&str]) -> (Option<i32>, Value) {
    let mut arguments = vec!["change", "rewrite-file", "rules.yml", "--json"];
    arguments.extend(more);
    let output = call(root, state, &arguments, None, &[]);
    let answer = serde_json::from_slice(&output.stdout).expect("a JSON outcome");
    (output.status.code(), answer)
}

fn write_rules(root: &Path, yaml: &str) {
    std::fs::write(root.join("rules.yml"), yaml).expect("a native rule file");
}

#[test]
fn ordered_native_rules_keep_constraints_file_filters_and_zero_rule_counts() {
    let root = crate::keys::workspace(
        &[
            ("src/a.ts", "foo(allowed); foo(other);\n"),
            ("src/held.ts", "foo(allowed);\n"),
        ],
        false,
    );
    let state = tempfile::tempdir().expect("state");
    write_rules(
        root.path(),
        "id: first\nlanguage: TypeScript\nfiles: ['src/**']\nignores: ['src/held.ts']\nrule: {pattern: foo($X)}\nconstraints: {X: {regex: '^allowed$'}}\nfix: bar($X)\n---\nid: second\nlanguage: TypeScript\nrule: {pattern: bar($X)}\nfix: baz($X)\n---\nid: disabled\nlanguage: TypeScript\nseverity: off\nrule: {pattern: baz($X)}\n",
    );
    let contents = || {
        ["src/a.ts", "src/held.ts", "rules.yml"]
            .map(|file| std::fs::read(root.path().join(file)).expect("a source or rule file"))
    };
    let before = contents();
    let (code, outcome) = run(root.path(), state.path(), &[]);
    assert_eq!(code, Some(0), "{outcome}");
    let plan = &outcome["value"]["plan"];
    assert_eq!(plan["edits"].as_array().expect("edits").len(), 1);
    assert_eq!(plan["edits"][0]["newText"], "baz");
    assert_eq!(
        plan["rewriteCounts"],
        json!([
            {"rule": 0, "replacements": 1, "files": ["src/a.ts"]},
            {"rule": 1, "replacements": 1, "files": ["src/a.ts"]},
            {"rule": 2, "replacements": 0, "files": []}
        ])
    );
    assert_eq!(
        contents(),
        before,
        "a preview writes no source or rule file"
    );
}

#[test]
fn an_unsupported_yaml_field_refuses_before_any_write() {
    let root = crate::keys::make_fixture("rust");
    let state = tempfile::tempdir().expect("state");
    write_rules(
        root.path(),
        "language: Rust\nrule: {pattern: helper($X)}\nfix: helper($X + 0)\nunknown: true\n",
    );
    assert_refused_without_writes(root.path(), state.path(), "pattern_not_admitted");
}

#[test]
fn native_rule_cycles_are_refused_before_any_source_write() {
    let root = crate::keys::make_fixture("rust");
    let state = tempfile::tempdir().expect("state");
    write_rules(
        root.path(),
        "id: one\nlanguage: Rust\nrule: {pattern: helper($X)}\nfix: other($X)\n---\nid: two\nlanguage: Rust\nrule: {pattern: other($X)}\nfix: helper($X)\n",
    );
    assert_refused_without_writes(root.path(), state.path(), "rewrite_not_settled");
}

#[test]
fn a_single_native_rule_reports_overlapping_matches_before_any_write() {
    let root = crate::keys::make_fixture("rust");
    let state = tempfile::tempdir().expect("state");
    write_rules(
        root.path(),
        "language: Rust\nrule: {pattern: helper($X)}\nfix: other($X)\n",
    );
    let source = root.path().join("src/lib.rs");
    let before = std::fs::read(&source).expect("source");
    let nested = String::from_utf8(before)
        .expect("UTF-8 source")
        .replacen("helper(side)", "helper(helper(side))", 1);
    std::fs::write(&source, nested).expect("nested source");
    let before = std::fs::read(&source).expect("nested source");

    let (code, outcome) = run(root.path(), state.path(), &[]);

    assert_eq!(code, Some(3), "{outcome}");
    assert_eq!(outcome["refusal"]["why"]["kind"], "rewrite_overlap");
    assert_eq!(std::fs::read(&source).expect("unchanged source"), before);
}

#[test]
fn a_single_native_rule_writes_once_and_can_be_recovered() {
    let root = crate::keys::make_fixture("rust");
    let state = tempfile::tempdir().expect("state");
    write_rules(
        root.path(),
        "id: wrap\nlanguage: Rust\nrule: {pattern: helper($X)}\nfix: helper($X + 0)\n",
    );
    let before = super::rewrite::lib(root.path());
    let (code, applied) = run(root.path(), state.path(), &["--apply"]);
    assert_eq!(code, Some(0), "{applied}");
    assert_eq!(
        applied["value"]["done"]["rewriteCounts"],
        json!([{ "rule": 0, "replacements": 1, "files": ["src/lib.rs"] }])
    );
    assert_eq!(
        super::rewrite::lib(root.path()),
        before.replacen("helper(side)", "helper(side + 0)", 1)
    );
    let (code, recovered) = super::rewrite::recover_applied(root.path(), state.path(), &applied);
    assert_eq!(code, Some(0), "{recovered}");
    assert_eq!(super::rewrite::lib(root.path()), before);
}

#[test]
fn a_stored_native_plan_is_refused_when_its_rule_file_changes_the_edits() {
    let root = crate::keys::make_fixture("rust");
    let state = tempfile::tempdir().expect("state");
    write_rules(
        root.path(),
        "language: Rust\nrule: {pattern: helper($X)}\nfix: helper($X + 0)\n",
    );
    let (code, preview) = run(root.path(), state.path(), &[]);
    assert_eq!(code, Some(0), "{preview}");
    write_rules(
        root.path(),
        "language: Rust\nrule: {pattern: helper($X)}\nfix: helper($X + 1)\n",
    );
    let before = digests(root.path());
    let (code, refused) = apply_request(
        root.path(),
        state.path(),
        &json!({"plan": preview["value"]["plan"]}),
    );
    assert_eq!(code, Some(3), "{refused}");
    assert_eq!(refused["refusal"]["why"]["kind"], "malformed_plan");
    assert_eq!(digests(root.path()), before);
}

fn assert_refused_without_writes(root: &Path, state: &Path, kind: &str) {
    let before = digests(root);
    let (code, outcome) = run(root, state, &["--apply"]);
    assert_eq!(code, Some(3), "{outcome}");
    assert_eq!(outcome["refusal"]["why"]["kind"], kind);
    assert_eq!(digests(root), before);
}
