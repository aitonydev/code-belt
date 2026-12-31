//! What a recovery does when a save lands on a file between its read and its publish. The save is
//! kept byte for byte, the file is not put back, and the recovery names it in a gap while the receipt
//! is kept. A save is made by rename, as an editor makes it, or in place. The save runs in the hook
//! that `recover` calls after each read and before each publish.

use std::path::{Path, PathBuf};

use code_contract::ChangeGap;

use super::{Recovery, recover};
use crate::change::receipt::{Kept, Manifest, Receipts, bytes_name};

const ID: &str = "0123456789abcdef0123456789abcdef";

/// Each file of the receipt: its bytes before the change, and its bytes after it.
const FILES: [(&str, &str, &str); 2] = [
    ("src/first.rs", "fn first() {}\n", "fn first_new() {}\n"),
    ("src/second.rs", "fn second() {}\n", "fn second_new() {}\n"),
];

/// The text of the file after the editor's save, between the change and its recovery.
const SAVED: &str = "fn second_saved() {}\n";

/// The reason given for a file that a save changed.
const CHANGED: &str = "it changed since the change, so it was not put back";

/// Writes `text` into the file at `path`, and makes its folders first.
fn write_workspace_file(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().expect("a folder")).expect("the folder");
    std::fs::write(path, text).expect("the file");
}

/// A receipt of `files` (path, bytes before the change, bytes after it), kept in a state folder of
/// its own, with each file of the workspace holding its bytes after the change.
fn create_receipt(workspace: &Path, files: &[(&str, &str, &str)]) -> (tempfile::TempDir, Receipts) {
    let state = tempfile::tempdir().expect("a state folder");
    let receipts =
        Receipts::locate(Some(state.path().to_path_buf()), None).expect("a receipts folder under an absolute state folder");
    let receipt = receipts.create(ID).expect("the receipt");
    let mut kept = Vec::new();
    for (index, (path, before, after)) in files.iter().enumerate() {
        write_workspace_file(&workspace.join(path), after);
        receipt
            .keep(index, before.as_bytes())
            .expect("the kept bytes");
        kept.push(Kept {
            file: (*path).to_owned(),
            before: Some(blake3::hash(before.as_bytes()).to_hex().to_string()),
            after: Some(blake3::hash(after.as_bytes()).to_hex().to_string()),
            bytes: Some(bytes_name(index)),
            before_mode: None,
            after_mode: None,
            metadata_recorded: false,
        });
    }
    receipt
        .record(&Manifest::new(workspace, ID.to_owned(), kept, Vec::new()))
        .expect("the manifest");
    (state, receipts)
}

/// A recovery of the first file of `FILES` in which a save landed between its read and its publish.
struct Saved {
    recovery: Recovery,
    receipts: Receipts,
    file: PathBuf,
    _state: tempfile::TempDir,
    _workspace: tempfile::TempDir,
}

/// Recovers the first file of `FILES`, calling `save` with its path between the read and the publish.
fn recover_past_a_save(save: &dyn Fn(&Path)) -> Saved {
    let workspace = tempfile::tempdir().expect("a workspace");
    let (state, receipts) = create_receipt(workspace.path(), &FILES[..1]);
    let file = workspace.path().join(FILES[0].0);
    let hook = || save(&file);
    let Ok(recovery) = recover(workspace.path(), &receipts, ID, &|| false, &hook) else {
        panic!("the recovery runs past the save");
    };
    Saved { recovery, receipts, file, _state: state, _workspace: workspace }
}

/// Asserts what a recovery returns when a save landed on the file: the save is kept byte for byte,
/// the file is not put back, one gap names it, and the receipt is kept.
fn assert_save_kept(saved: &Saved, text: &str) {
    assert_eq!(
        std::fs::read_to_string(&saved.file).expect("the file"),
        text,
        "the save is kept byte for byte"
    );
    assert!(
        saved.recovery.done.restored.is_empty(),
        "the file is not put back"
    );
    let [ChangeGap::Unresolved { file, reason }] = saved.recovery.gaps.as_slice() else {
        panic!("one gap names the saved file");
    };
    assert_eq!(file.as_str(), FILES[0].0);
    assert_eq!(reason, CHANGED);
    assert!(saved.receipts.manifest(ID).is_ok(), "the receipt is kept");
}

#[test]
fn a_file_saved_during_a_recovery_keeps_its_save_and_is_not_put_back() {
    let workspace = tempfile::tempdir().expect("a workspace");
    let (_state, receipts) = create_receipt(workspace.path(), &FILES);
    let first = workspace.path().join(FILES[0].0);
    let second = workspace.path().join(FILES[1].0);
    // Called before each restoring write. Once the first file holds its earlier bytes, the second
    // is saved.
    let stop = || {
        if std::fs::read_to_string(&first).is_ok_and(|read| read == FILES[0].1) {
            write_workspace_file(&second, SAVED);
        }
        false
    };
    let Ok(recovery) = recover(workspace.path(), &receipts, ID, &stop, &|| {}) else {
        panic!("the recovery runs past the save");
    };
    assert_eq!(
        recovery.done.restored.len(),
        1,
        "only the first file is put back"
    );
    assert_eq!(recovery.done.restored[0].as_str(), FILES[0].0);
    let [ChangeGap::Unresolved { file, reason }] = recovery.gaps.as_slice() else {
        panic!("one gap names the saved file");
    };
    assert_eq!(file.as_str(), FILES[1].0);
    assert_eq!(reason, CHANGED);
    assert_eq!(
        std::fs::read_to_string(&second).expect("the file"),
        SAVED,
        "the save is kept"
    );
    assert_eq!(
        std::fs::read_to_string(&first).expect("the file"),
        FILES[0].1,
        "the first file keeps its earlier bytes"
    );
}

#[test]
fn a_save_by_rename_between_the_read_and_the_publish_is_kept_and_not_put_back() {
    let saved = recover_past_a_save(&|file| {
        let saving = file.with_extension("saving");
        std::fs::write(&saving, SAVED).expect("the saving file");
        std::fs::rename(&saving, file).expect("the rename over the file");
    });
    assert_save_kept(&saved, SAVED);
}

#[test]
fn an_in_place_write_between_the_read_and_the_publish_is_kept_and_not_put_back() {
    let saved = recover_past_a_save(&|file| {
        std::fs::write(file, SAVED).expect("the editor's in-place save");
    });
    assert_save_kept(&saved, SAVED);
}

#[test]
fn a_file_that_still_holds_the_change_is_put_back() {
    let workspace = tempfile::tempdir().expect("a workspace");
    let (_state, receipts) = create_receipt(workspace.path(), &FILES[..1]);
    let file = workspace.path().join(FILES[0].0);
    let Ok(recovery) = recover(workspace.path(), &receipts, ID, &|| false, &|| {}) else {
        panic!("the recovery runs");
    };
    assert!(recovery.gaps.is_empty(), "no file is left behind");
    assert_eq!(recovery.done.restored.len(), 1, "the file is put back");
    assert_eq!(
        std::fs::read_to_string(&file).expect("the file"),
        FILES[0].1,
        "the earlier bytes are put back"
    );
}

#[test]
fn a_recovery_stopped_before_its_first_write_names_every_file_in_a_gap() {
    let workspace = tempfile::tempdir().expect("a workspace");
    let (_state, receipts) = create_receipt(workspace.path(), &FILES);
    // The first call is the check before any file is read; every later call says stop.
    let calls = std::cell::Cell::new(0_u32);
    let stop = || {
        calls.set(calls.get() + 1);
        calls.get() > 1
    };
    let Ok(recovery) = recover(workspace.path(), &receipts, ID, &stop, &|| {}) else {
        panic!("the recovery starts and stops part way");
    };
    assert!(recovery.done.restored.is_empty(), "no file is put back");
    let [
        ChangeGap::Unresolved { file: first, reason: first_reason },
        ChangeGap::Unresolved { file: second, reason: second_reason },
    ] = recovery.gaps.as_slice()
    else {
        panic!("a gap names each file of the receipt: {:?}", recovery.gaps);
    };
    assert_eq!(first.as_str(), FILES[0].0);
    assert_eq!(first_reason, "the recovery was stopped");
    assert_eq!(second.as_str(), FILES[1].0);
    assert_eq!(
        second_reason,
        "not put back after an earlier stop: the recovery was stopped"
    );
    for (path, _, after) in FILES {
        assert_eq!(
            std::fs::read_to_string(workspace.path().join(path)).expect("the file"),
            after,
            "{path} keeps what the change wrote"
        );
    }
    assert!(receipts.manifest(ID).is_ok(), "the receipt is kept");
}
