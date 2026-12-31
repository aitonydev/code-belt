//! A package-link break cannot make a rename plan complete or authorize stale or forged edits.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::Path;
use std::process::Output;

use serde_json::{Value, json};
use tempfile::TempDir;

use super::{apply_request, call, edits, receipts};
use crate::asking::list;
use crate::keys::make_fixture;

const FILES: [&str; 2] = ["packages/core/src/index.ts", "packages/app/src/use.ts"];
const KEY: [&str; 3] = [
    "packages/app/src/use.ts:1:10-16=renamed",
    "packages/app/src/use.ts:2:22-28=renamed",
    "packages/core/src/index.ts:1:17-23=renamed",
];
const SPECIFIER: &str = "@fix/core";

/// The fixture's two active sources and the real workspace package link.
fn workspace() -> TempDir {
    let root = make_fixture("typescript");
    for folder in ["packages/core/src", "packages/app/src", "packages/app/test"] {
        let path = root.path().join(folder);
        if path.exists() {
            std::fs::remove_dir_all(path).expect("remove unrelated fixture sources");
        }
    }
    write(
        root.path(),
        FILES[0],
        "export function target(): number { return 1; }\n",
    );
    write(
        root.path(),
        FILES[1],
        "import { target } from '@fix/core';\nexport const first = target();\n",
    );
    write(
        root.path(),
        "packages/core/package.json",
        r#"{"name":"@fix/core","private":true,"exports":{".":"./src/index.ts"}}"#,
    );
    root
}

fn write(root: &Path, file: &str, contents: &str) {
    let path = root.join(file);
    std::fs::create_dir_all(path.parent().expect("parent directory")).expect("create parent directory");
    std::fs::write(path, contents).expect("write fixture file");
}

fn link(root: &Path) -> std::path::PathBuf {
    root.join("node_modules/@fix/core")
}

fn remove_link(root: &Path) {
    std::fs::remove_file(link(root)).expect("remove workspace package link");
}

fn restore_link(root: &Path) {
    std::os::unix::fs::symlink("../../packages/core", link(root)).expect("restore workspace package link");
}

fn snapshot(root: &Path) -> Vec<(String, String, Vec<u8>)> {
    FILES
        .iter()
        .map(|file| {
            let bytes = std::fs::read(root.join(file)).expect("fixture source");
            let mut hasher = DefaultHasher::new();
            bytes.hash(&mut hasher);
            (
                (*file).to_owned(),
                format!("{:016x}", hasher.finish()),
                bytes,
            )
        })
        .collect()
}

fn rename(root: &Path, state: &Path, arguments: &[&str]) -> (Output, Value) {
    let mut args = vec![
        "change",
        "rename",
        "packages/core/src/index.ts#target",
        "renamed",
    ];
    args.extend(arguments);
    args.push("--json");
    let output = call(root, state, &args, None, &[]);
    let answer = serde_json::from_slice(&output.stdout).expect("one JSON answer");
    (output, answer)
}

fn plan(root: &Path, state: &Path) -> Value {
    let (output, answer) = rename(root, state, &[]);
    assert_eq!(output.status.code(), Some(0), "{answer}");
    assert_eq!(answer["kind"], "answered", "{answer}");
    answer["value"]["plan"].clone()
}

fn assert_keyed(plan: &Value) {
    assert_eq!(edits(&plan["edits"]), KEY);
    assert_eq!(list(&plan["files"]).len(), 2, "{plan}");
}

fn refused_without_write(root: &Path, state: &Path, plan: &Value) {
    let before = snapshot(root);
    let (code, answer) = apply_request(root, state, &json!({ "plan": plan }));
    assert_eq!(
        snapshot(root),
        before,
        "refusal preserves the source digests and bytes; exit={code:?}; answer={answer}"
    );
    assert_eq!(code, Some(3), "{answer}");
    assert!(!receipts(state).exists(), "a refusal creates no receipt");
}

fn has_unresolved_import(answer: &Value) -> bool {
    list(&answer["coverage"]["gaps"]).iter().any(|gap| {
        gap["kind"] == "search"
            && gap["gap"]["kind"] == "unresolved_import"
            && gap["gap"]["file"] == FILES[1]
            && gap["gap"]["specifier"] == SPECIFIER
    })
}

#[test]
fn a_connected_workspace_package_has_the_three_keyed_edits_across_two_files() {
    let root = workspace();
    let state = tempfile::tempdir().expect("state folder");
    let before = snapshot(root.path());
    assert_keyed(&plan(root.path(), state.path()));
    assert_eq!(snapshot(root.path()), before, "preview writes nothing");
}

#[test]
fn rename_leaves_a_same_name_import_bound_to_another_module_unchanged() {
    let root = workspace();
    let state = tempfile::tempdir().expect("state folder");
    let other = "packages/app/src/other-use.ts";
    write(
        root.path(),
        "packages/app/src/other.ts",
        "export function target(): number { return 0; }\n",
    );
    write(
        root.path(),
        other,
        "import { target } from './other';\nexport const independent = target();\n",
    );
    let before = std::fs::read(root.path().join(other)).expect("the independent import");
    assert_keyed(&plan(root.path(), state.path()));
    assert_eq!(
        std::fs::read(root.path().join(other)).expect("the independent import"),
        before,
        "the same spelling in another resolved module is not a reference"
    );
}

#[test]
fn a_broken_package_link_makes_the_preview_incomplete_and_names_the_import() {
    let root = workspace();
    let state = tempfile::tempdir().expect("state folder");
    remove_link(root.path());
    let (output, answer) = rename(root.path(), state.path(), &[]);
    assert_eq!(output.status.code(), Some(2), "{answer}");
    assert_eq!(answer["kind"], "incomplete", "{answer}");
    assert!(has_unresolved_import(&answer), "{answer}");
}

#[test]
fn rename_apply_on_a_broken_package_link_writes_no_source_bytes() {
    let root = workspace();
    let state = tempfile::tempdir().expect("state folder");
    remove_link(root.path());
    let before = snapshot(root.path());
    let (output, answer) = rename(root.path(), state.path(), &["--apply"]);
    assert_eq!(
        snapshot(root.path()),
        before,
        "incomplete rename writes nothing; exit={:?}; answer={answer}",
        output.status.code()
    );
    assert_eq!(output.status.code(), Some(2), "{answer}");
    assert_eq!(answer["kind"], "incomplete", "{answer}");
    assert!(
        !receipts(state.path()).exists(),
        "an incomplete plan creates no receipt"
    );
}

#[test]
fn apply_refuses_a_complete_plan_after_its_package_link_is_removed() {
    let root = workspace();
    let state = tempfile::tempdir().expect("state folder");
    let healthy_plan = plan(root.path(), state.path());
    assert_keyed(&healthy_plan);
    remove_link(root.path());
    refused_without_write(root.path(), state.path(), &healthy_plan);
}

#[test]
fn apply_refuses_a_complete_plan_with_one_keyed_edit_removed() {
    let root = workspace();
    let state = tempfile::tempdir().expect("state folder");
    let mut forged = plan(root.path(), state.path());
    forged["edits"].as_array_mut().expect("edits").remove(1);
    refused_without_write(root.path(), state.path(), &forged);
}

#[test]
fn apply_refuses_a_complete_plan_with_one_keyed_edit_altered() {
    let root = workspace();
    let state = tempfile::tempdir().expect("state folder");
    let mut forged = plan(root.path(), state.path());
    forged["edits"][1]["newText"] = "forged".into();
    refused_without_write(root.path(), state.path(), &forged);
}

#[test]
fn restoring_the_package_link_restores_all_three_keyed_edits() {
    let root = workspace();
    let state = tempfile::tempdir().expect("state folder");
    remove_link(root.path());
    let _ = rename(root.path(), state.path(), &[]);
    restore_link(root.path());
    assert_keyed(&plan(root.path(), state.path()));
}
