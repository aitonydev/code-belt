//! `change recover` on the receipt of an applied change. A file that still holds what the change wrote
//! gets its earlier bytes back. A file that holds its earlier bytes is skipped. A file that changed since
//! the change refuses the whole recovery before any file is written, and so does a receipt whose kept
//! bytes are missing or that is unknown.

use std::collections::BTreeMap;
use std::path::Path;

use serde_json::{Value, json};
use tempfile::TempDir;

use super::typescript::{TS_FILES, typescript_rename};
use super::{call, digests, receipts, rename};
use crate::asking::text;
use crate::keys::make_fixture;

#[path = "leftovers.rs"]
mod leftovers;

/// Applies the rename of `helper` to `assist` on the Rust fixture, and returns the receipt it kept.
fn applied_rename(root: &Path, state: &Path) -> String {
    let (code, answer) = rename(root, state, &["assist", "--apply"]);
    assert_eq!(code, Some(0), "{answer}");
    text(&answer["value"]["done"]["recovery"]["receipt"]).to_owned()
}

/// A Rust fixture with its state folder, the bytes of its files before the change, and the receipt of
/// its applied rename.
fn applied_fixture() -> (TempDir, TempDir, BTreeMap<String, Vec<u8>>, String) {
    let root = make_fixture("rust");
    let state = tempfile::tempdir().expect("a state folder");
    let before = digests(root.path());
    let receipt = applied_rename(root.path(), state.path());
    (root, state, before, receipt)
}

/// Asserts that a recovery was refused because `file` changed since the change.
fn assert_changed_since(code: Option<i32>, answer: &Value, file: &str) {
    assert_eq!(code, Some(3), "{answer}");
    assert_eq!(answer["refusal"]["kind"], "snapshot_changed", "{answer}");
    assert_eq!(answer["refusal"]["file"], file, "{answer}");
}

fn assert_receipt_refused(code: Option<i32>, answer: &Value, kind: &str) {
    assert_eq!(code, Some(3), "{answer}");
    assert_eq!(answer["refusal"]["why"]["kind"], kind, "{answer}");
}

/// Runs `change recover` on one receipt, and returns its exit status and its answer.
fn recover(root: &Path, state: &Path, receipt: &str) -> (Option<i32>, Value) {
    let output = call(
        root,
        state,
        &["change", "recover", receipt, "--json"],
        None,
        &[],
    );
    let answer = serde_json::from_slice(&output.stdout).expect("one line of JSON");
    (output.status.code(), answer)
}

fn recover_successfully(root: &Path, state: &Path, receipt: &str) -> Value {
    let (code, answer) = recover(root, state, receipt);
    assert_eq!(code, Some(0), "{answer}");
    assert_eq!(answer["kind"], "answered", "{answer}");
    answer
}

#[test]
fn a_recovery_puts_back_the_bytes_that_the_change_wrote() {
    let (root, state, before, receipt) = applied_fixture();
    assert_ne!(digests(root.path()), before, "the change wrote the source");
    let answer = recover_successfully(root.path(), state.path(), &receipt);
    assert_eq!(answer["value"]["receipt"], receipt);
    assert_eq!(answer["value"]["restored"], json!(["src/lib.rs"]));
    assert_eq!(answer["value"]["skipped"], json!([]));
    assert_eq!(digests(root.path()), before, "the earlier bytes are back");
}

const NOTE: &str = "note.md";
const BEFORE: &str = "# before\n";
const AFTER: &str = "# after\n";

fn applied_note() -> (TempDir, TempDir, String) {
    let root = crate::keys::workspace(&[(NOTE, BEFORE)], true);
    let state = tempfile::tempdir().expect("a state folder");
    let receipt = apply_note(root.path(), state.path());
    (root, state, receipt)
}

fn apply_note(root: &Path, state: &Path) -> String {
    let output = super::call_with_input(
        root,
        state,
        &["change", "batch", "--apply", "--json"],
        Some(b"<<<<<<< swap note.md\n# before\n=======\n# after\n>>>>>>>\nend 1\n"),
        &[],
    );
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let applied: Value = serde_json::from_slice(&output.stdout).expect("one JSON answer");
    text(&applied["value"]["done"]["change"]["recovery"]["receipt"]).to_owned()
}

#[test]
fn a_receipt_refuses_another_checkout_with_identical_after_bytes() {
    let (root, state, receipt) = applied_note();
    let sibling = tempfile::tempdir().expect("a sibling worktree folder");
    let added = std::process::Command::new("git")
        .current_dir(root.path())
        .env_remove("GIT_DIR")
        .env_remove("GIT_INDEX_FILE")
        .env_remove("GIT_WORK_TREE")
        .args(["worktree", "add", "--detach"])
        .arg(sibling.path())
        .arg("HEAD")
        .output()
        .expect("create a Git worktree of the fixture");
    assert!(added.status.success(), "{added:?}");
    let original = root.path().join(NOTE);
    let other = sibling.path().join(NOTE);
    std::fs::copy(&original, &other).expect("matching after-bytes and mode");
    let staging = sibling.path().join(format!(".code-{receipt}-0.tmp"));
    std::fs::copy(&original, &staging).expect("a matching staging file");

    let (code, answer) = recover(sibling.path(), state.path(), &receipt);
    assert_eq!(code, Some(3), "{answer}");
    assert_eq!(answer["refusal"]["why"]["kind"], "receipt_wrong_workspace");
    assert_eq!(std::fs::read_to_string(other).expect("sibling note"), AFTER);
    assert_eq!(
        std::fs::read_to_string(staging).expect("sibling staging file"),
        AFTER
    );
    assert_eq!(
        std::fs::read_to_string(&original).expect("root note"),
        AFTER
    );
    recover_successfully(root.path(), state.path(), &receipt);
    assert_eq!(
        std::fs::read_to_string(original).expect("recovered note"),
        BEFORE
    );
}

#[test]
fn a_rootless_receipt_is_kept_and_recovery_is_refused() {
    let (root, state, receipt) = applied_note();
    let path = receipts(state.path()).join(&receipt).join("manifest.json");
    let mut manifest = super::manifest(state.path(), &receipt);
    manifest
        .as_object_mut()
        .expect("a manifest object")
        .remove("root");
    let legacy = serde_json::to_vec(&manifest).expect("a legacy manifest");
    std::fs::write(&path, &legacy).expect("a receipt without its checkout root");

    let (code, answer) = recover(root.path(), state.path(), &receipt);
    assert_receipt_refused(code, &answer, "receipt_without_workspace");
    assert!(
        text(&answer["refusal"]["why"]["reason"]).contains("restore manually"),
        "{answer}"
    );
    assert_eq!(
        std::fs::read_to_string(root.path().join(NOTE)).expect("the edited note"),
        AFTER
    );
    assert_eq!(
        std::fs::read(path).expect("the legacy receipt stays"),
        legacy
    );
}

#[cfg(unix)]
#[test]
fn a_receipt_recovers_a_checkout_whose_path_is_not_utf8() {
    use std::os::unix::ffi::OsStrExt;

    let checkout = tempfile::tempdir().expect("a checkout parent");
    let root = checkout
        .path()
        .join(std::ffi::OsStr::from_bytes(b"checkout-\xff"));
    std::fs::create_dir(&root).expect("the checkout");
    std::fs::write(root.join(NOTE), BEFORE).expect("the original note");
    let state = tempfile::tempdir().expect("a state folder");
    let receipt = apply_note(&root, state.path());
    assert_eq!(
        std::fs::read_to_string(root.join(NOTE)).expect("the edited note"),
        AFTER
    );

    recover_successfully(&root, state.path(), &receipt);
    assert_eq!(
        std::fs::read_to_string(root.join(NOTE)).expect("the recovered note"),
        BEFORE
    );
}

#[test]
fn a_file_saved_since_the_change_refuses_the_recovery_and_keeps_the_save() {
    let (root, state, _, receipt) = applied_fixture();
    let lib = root.path().join("src/lib.rs");
    let mut saved = std::fs::read_to_string(&lib).expect("the source");
    saved.push_str("// saved after the change\n");
    std::fs::write(&lib, &saved).expect("the editor's save");
    let after_save = digests(root.path());
    let (code, answer) = recover(root.path(), state.path(), &receipt);
    assert_changed_since(code, &answer, "src/lib.rs");
    assert_eq!(
        digests(root.path()),
        after_save,
        "a refused recovery writes nothing"
    );
    assert!(
        receipts(state.path())
            .join(&receipt)
            .join("manifest.json")
            .is_file(),
        "the receipt stays for a later try"
    );
}

/// One saved file of three that the change wrote refuses the whole recovery. The two files written
/// before it in the receipt keep the bytes that the change gave them, and the save stays.
#[test]
fn a_file_saved_since_a_multi_file_change_refuses_the_whole_recovery() {
    let root = crate::keys::workspace(&TS_FILES, true);
    let state = tempfile::tempdir().expect("a state folder");
    let (_, applied) = typescript_rename(root.path(), state.path(), "assist");
    let receipt = text(&applied["value"]["done"]["recovery"]["receipt"]).to_owned();
    let read = |name: &str| std::fs::read(root.path().join(name)).expect("a file of the workspace");
    let written_api = read("src/api.ts");
    let written_main = read("src/main.ts");
    let loose = root.path().join("loose.ts");
    let mut saved = std::fs::read_to_string(&loose).expect("the unowned file");
    saved.push_str("// saved after the change\n");
    std::fs::write(&loose, &saved).expect("the editor's save");
    let (code, answer) = recover(root.path(), state.path(), &receipt);
    assert_changed_since(code, &answer, "loose.ts");
    assert_eq!(read("src/api.ts"), written_api, "no file was put back");
    assert_eq!(read("src/main.ts"), written_main, "no file was put back");
    assert_eq!(
        std::fs::read_to_string(&loose).expect("the unowned file"),
        saved,
        "the save stays"
    );
}

#[test]
fn a_file_already_put_back_is_skipped_by_a_second_recovery() {
    let (root, state, before, receipt) = applied_fixture();
    let (code, first) = recover(root.path(), state.path(), &receipt);
    assert_eq!(code, Some(0), "{first}");
    let (code, second) = recover(root.path(), state.path(), &receipt);
    assert_eq!(code, Some(0), "{second}");
    assert_eq!(second["value"]["restored"], json!([]));
    assert_eq!(second["value"]["skipped"], json!(["src/lib.rs"]));
    assert_eq!(digests(root.path()), before);
}

#[test]
fn a_receipt_missing_the_bytes_it_keeps_is_refused_and_writes_nothing() {
    let root = make_fixture("rust");
    let state = tempfile::tempdir().expect("a state folder");
    let receipt = applied_rename(root.path(), state.path());
    let after = digests(root.path());
    std::fs::remove_file(receipts(state.path()).join(&receipt).join("0.bytes")).expect("the bytes that the receipt keeps");
    let (code, answer) = recover(root.path(), state.path(), &receipt);
    assert_receipt_refused(code, &answer, "receipt_unknown");
    assert_eq!(
        digests(root.path()),
        after,
        "a receipt that does not hold together writes nothing"
    );
}

#[test]
fn an_unknown_receipt_is_refused_and_writes_nothing() {
    let root = make_fixture("rust");
    let state = tempfile::tempdir().expect("a state folder");
    let before = digests(root.path());
    let (code, answer) = recover(
        root.path(),
        state.path(),
        "00000000000000000000000000000000",
    );
    assert_receipt_refused(code, &answer, "receipt_unknown");
    assert_eq!(digests(root.path()), before);
    assert!(
        !receipts(state.path()).exists(),
        "a refused recovery keeps no receipt"
    );
}
