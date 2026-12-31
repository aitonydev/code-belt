#[cfg(unix)]
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use super::support::{call, receipts};
use crate::asking::{path_with_tsrs, text};
use crate::keys::make_fixture;

fn delete(root: &Path, state: &Path, target: &str, apply: bool) -> serde_json::Value {
    let mut args = vec!["change", "delete", target];
    if apply {
        args.push("--apply");
    }
    args.push("--json");
    let output = call(root, state, &args, None, &[]);
    serde_json::from_slice(&output.stdout).expect("one JSON answer")
}

fn fixture() -> (tempfile::TempDir, tempfile::TempDir, PathBuf) {
    let root = make_fixture("typescript");
    let state = tempfile::tempdir().expect("state folder");
    let path = root.path().join("packages/core/src/unused.ts");
    (root, state, path)
}

/// The fixture with its two projects built, so that the compiler lists the files they own.
fn built_fixture() -> (tempfile::TempDir, tempfile::TempDir, PathBuf) {
    let (root, state, path) = fixture();
    std::fs::remove_file(root.path().join("scripts/seed.ts")).expect("remove unowned script");
    build_project(root.path(), "packages/core/tsconfig.json");
    build_project(root.path(), "packages/app/tsconfig.json");
    (root, state, path)
}

/// Recovers a receipt, which must answer, and returns the answer.
fn recover(root: &Path, state: &Path, receipt: &str) -> serde_json::Value {
    let recovered = call(
        root,
        state,
        &["change", "recover", receipt, "--json"],
        None,
        &[],
    );
    assert_eq!(recovered.status.code(), Some(0));
    let recovered: serde_json::Value = serde_json::from_slice(&recovered.stdout).expect("one JSON answer");
    assert_eq!(recovered["kind"], "answered", "{recovered}");
    recovered
}

/// An applied change keeps its receipt's manifest until the change is recovered.
fn assert_receipt_kept(state: &Path, receipt: &str) {
    assert!(
        receipts(state)
            .join(receipt)
            .join("manifest.json")
            .is_file()
    );
}

#[test]
fn an_unused_private_declaration_is_applied_and_recovered() {
    let (root, state, path) = built_fixture();
    let before = std::fs::read_to_string(&path).expect("source file");

    let applied = delete(
        root.path(),
        state.path(),
        "packages/core/src/unused.ts#unusedPrivate",
        true,
    );

    assert_eq!(applied["kind"], "answered", "{applied}");
    assert_eq!(applied["value"]["effected"], "applied", "{applied}");
    let after = std::fs::read_to_string(&path).expect("changed source");
    assert!(!after.contains("function unusedPrivate"));
    assert!(after.contains("function testOnly"));
    let receipt = text(&applied["value"]["done"]["recovery"]["receipt"]).to_owned();
    assert_receipt_kept(state.path(), &receipt);

    recover(root.path(), state.path(), &receipt);
    assert_eq!(
        std::fs::read_to_string(path).expect("restored source"),
        before
    );
}

#[cfg(unix)]
#[test]
fn an_unused_file_is_deleted_and_recovered_with_its_bytes_and_mode() {
    let (root, state, _) = built_fixture();
    // The core package exports every file of its source through a wildcard, so a core file has an
    // outside consumer. The app package exports nothing, so an unused app file is deletable.
    let path = root.path().join("packages/app/src/orphan.ts");
    let before = b"const orphan = true;\nexport {};\n".to_vec();
    std::fs::write(&path, &before).expect("an unused source file");
    let mode = std::fs::metadata(&path).expect("metadata").mode() & 0o7777;

    let planned = delete(
        root.path(),
        state.path(),
        "packages/app/src/orphan.ts",
        false,
    );
    assert_eq!(planned["kind"], "answered", "{planned}");
    assert_eq!(planned["value"]["effected"], "planned", "{planned}");
    assert_eq!(
        planned["value"]["plan"]["fileChanges"][0],
        serde_json::json!({"kind":"delete","file":"packages/app/src/orphan.ts"})
    );
    assert_eq!(std::fs::read(&path).expect("unwritten file"), before);
    assert!(!receipts(state.path()).exists(), "a plan keeps no receipt");

    let applied = delete(
        root.path(),
        state.path(),
        "packages/app/src/orphan.ts",
        true,
    );

    assert_eq!(applied["kind"], "answered", "{applied}");
    assert_eq!(applied["value"]["effected"], "applied", "{applied}");
    assert!(!path.exists(), "the file is deleted");
    let receipt = text(&applied["value"]["done"]["recovery"]["receipt"]).to_owned();
    let manifest = super::support::manifest(state.path(), &receipt);
    assert_eq!(manifest["files"][0]["metadataRecorded"], true);
    assert_eq!(manifest["files"][0]["beforeMode"], mode);
    assert_eq!(manifest["files"][0]["afterMode"], serde_json::Value::Null);
    let saved_bytes = text(&manifest["files"][0]["bytes"]);
    assert_eq!(
        std::fs::read(receipts(state.path()).join(&receipt).join(saved_bytes)).expect("receipt bytes"),
        before
    );
    assert_receipt_kept(state.path(), &receipt);

    recover(root.path(), state.path(), &receipt);
    assert_eq!(std::fs::read(&path).expect("restored file"), before);
    assert_eq!(
        std::fs::metadata(path).expect("restored metadata").mode() & 0o7777,
        mode
    );
}

fn build_project(root: &Path, project: &str) {
    let output = std::process::Command::new("tsc")
        .args(["--build", project])
        .current_dir(root)
        .env("PATH", path_with_tsrs())
        .output()
        .expect("tsc runs");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stdout)
    );
}

#[test]
fn a_referenced_declaration_is_refused_without_a_receipt_or_write() {
    let (root, state, path) = fixture();
    let before = std::fs::read(&path).expect("source bytes");

    let refused = delete(
        root.path(),
        state.path(),
        "packages/core/src/unused.ts#testOnly",
        true,
    );

    assert_eq!(refused["kind"], "refused", "{refused}");
    assert_eq!(refused["refusal"]["why"]["kind"], "delete_not_allowed");
    assert!(text(&refused["refusal"]["why"]["reason"]).contains("references"));
    assert_eq!(std::fs::read(path).expect("unchanged source"), before);
    assert!(!receipts(state.path()).exists());
}

#[test]
fn an_incomplete_live_answer_is_refused_without_a_receipt_or_write() {
    let (root, state, path) = fixture();
    let before = std::fs::read(&path).expect("source bytes");
    std::fs::write(
        root.path().join("scripts/unowned.ts"),
        "const observed = unusedPrivate();\n",
    )
    .expect("add an unowned candidate");

    let refused = delete(
        root.path(),
        state.path(),
        "packages/core/src/unused.ts#unusedPrivate",
        true,
    );

    assert_eq!(refused["kind"], "refused", "{refused}");
    assert_eq!(refused["refusal"]["why"]["kind"], "delete_not_allowed");
    let reason = text(&refused["refusal"]["why"]["reason"]);
    assert!(
        reason.contains("incomplete") || reason.contains("gap"),
        "{reason}"
    );
    assert_eq!(std::fs::read(path).expect("unchanged source"), before);
    assert!(!receipts(state.path()).exists());
}

#[test]
fn a_name_that_shares_its_statement_with_a_used_one_is_no_yes_and_is_not_deleted() {
    let (root, state, _) = fixture();
    let path = root.path().join("packages/core/src/pair.ts");
    let source = "const [first, second] = [1, 2];\nexport const sum = first + 1;\n";
    std::fs::write(&path, source).expect("a source file");
    std::fs::remove_file(root.path().join("scripts/seed.ts")).expect("remove unowned script");
    build_project(root.path(), "packages/core/tsconfig.json");
    build_project(root.path(), "packages/app/tsconfig.json");
    let target = "packages/core/src/pair.ts#second";

    let asked = call(
        root.path(),
        state.path(),
        &["can-delete", target],
        None,
        &[],
    );
    let refused = delete(root.path(), state.path(), target, true);

    let said = String::from_utf8(asked.stdout).expect("text");
    assert!(said.starts_with("no: "), "{said}");
    assert!(said.contains("first"), "{said}");
    assert_eq!(refused["kind"], "refused", "{refused}");
    assert_eq!(refused["refusal"]["kind"], "change_refused", "{refused}");
    assert_eq!(
        refused["refusal"]["why"]["used"],
        serde_json::json!(["first"]),
        "{refused}"
    );
    assert_eq!(std::fs::read_to_string(&path).expect("source file"), source);
}
