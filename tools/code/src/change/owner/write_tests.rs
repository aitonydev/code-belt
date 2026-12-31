//! The write-time comparison of a planned file. A save of a file that the plan has not yet written
//! stops the change at that file: the save stays, and the files before it keep their new bytes. The
//! second file is saved from inside the stop closure, which `write_each` calls before each write,
//! once the first file holds its new bytes.

#[cfg(unix)]
use std::os::unix::fs::MetadataExt;
use std::path::Path;

use code_contract::WorkspacePath;

use super::super::prepare::Planned;
use super::{Stop, write_each};
use crate::change::target::Root;

/// Each planned file, its text before the plan, and its text after the plan.
const FILES: [(&str, &str, &str); 2] = [
    ("src/first.rs", "fn first() {}\n", "fn first_new() {}\n"),
    ("src/second.rs", "fn second() {}\n", "fn second_new() {}\n"),
];

/// The text of the second file after the editor's save, between the plan and its write.
const SAVED: &str = "fn second_saved() {}\n";

/// Writes the files of the plan into `dir`, each with its text before the plan, and returns the
/// plan.
fn planned(dir: &Path) -> Vec<Planned> {
    FILES
        .iter()
        .map(|(path, before, after)| {
            let file = dir.join(path);
            std::fs::create_dir_all(file.parent().expect("a folder")).expect("the folder");
            std::fs::write(&file, before).expect("the file of the plan");
            #[cfg(unix)]
            let mode = std::fs::metadata(&file).expect("file metadata").mode() & 0o7777;
            #[cfg(not(unix))]
            let mode = 0o644;
            Planned {
                file: WorkspacePath::parse(path).expect("a workspace path"),
                before: Some((*before).to_owned()),
                digest: Some(blake3::hash(before.as_bytes())),
                before_mode: Some(mode),
                after: Some((*after).to_owned()),
                after_mode: Some(mode),
            }
        })
        .collect()
}

/// Whether the file at `path` holds `text`. The read is made here, so that a test body reads
/// no file.
fn holds(path: &Path, text: &str) -> bool {
    std::fs::read_to_string(path).is_ok_and(|read| read == text)
}

/// Saves `text` into the file at `path`, as an editor does. The write is made here, so that a test
/// body writes no file.
fn save(path: &Path, text: &str) {
    std::fs::write(path, text).expect("the editor's save");
}

/// The text of the file at `path`.
fn text_of(path: &Path) -> String {
    std::fs::read_to_string(path).expect("the file")
}

#[test]
fn a_file_saved_between_two_writes_keeps_its_save_and_stops_the_change() {
    let dir = tempfile::tempdir().expect("a folder");
    let planned = planned(dir.path());
    let root = Root::open(dir.path()).expect("the workspace");
    let first = dir.path().join(FILES[0].0);
    let second = dir.path().join(FILES[1].0);
    // Called before each write. Once the first file holds its new bytes, the second file is saved.
    let stop = || {
        if holds(&first, FILES[0].2) {
            save(&second, SAVED);
        }
        false
    };
    let writes = write_each(
        &root,
        &planned,
        &[],
        "0123456789abcdef0123456789abcdef",
        &stop,
    );
    assert_eq!(
        writes.applied.len(),
        1,
        "only the first file is applied; blocked={:?}",
        writes.blocked.as_ref().map(|blocked| blocked.stop.reason())
    );
    assert_eq!(writes.applied[0].as_str(), FILES[0].0);
    let blocked = writes.blocked.expect("the second write stops the change");
    assert_eq!(blocked.file.as_str(), FILES[1].0);
    assert!(
        matches!(blocked.stop, Stop::Changed),
        "the save stops the change"
    );
    assert_eq!(
        blocked.stop.reason(),
        "it changed after the plan read it, so the change stopped here"
    );
    assert_eq!(text_of(&second), SAVED, "the save is kept");
    assert_eq!(
        text_of(&first),
        FILES[0].2,
        "the first file keeps its new bytes"
    );
}

/// A file to create in `src/new/deep`, which does not exist, and the three folders it needs.
fn created_in_new_folders() -> (Vec<Planned>, Vec<WorkspacePath>) {
    let file = WorkspacePath::parse("src/new/deep/made.rs").expect("a workspace path");
    let planned = vec![Planned {
        file,
        before: None,
        digest: None,
        before_mode: None,
        after: Some("fn made() {}\n".to_owned()),
        after_mode: Some(0o644),
    }];
    let folders = ["src", "src/new", "src/new/deep"].map(|folder| WorkspacePath::parse(folder).expect("a workspace path"));
    (planned, folders.to_vec())
}

fn present(path: &Path) -> bool {
    path.exists()
}

fn make_folder(path: &Path) {
    std::fs::create_dir_all(path).expect("a folder");
}

#[test]
fn a_change_stopped_before_its_first_write_removes_the_folders_it_made() {
    let dir = tempfile::tempdir().expect("a folder");
    let root = Root::open(dir.path()).expect("the workspace");
    let (planned, folders) = created_in_new_folders();
    let writes = write_each(
        &root,
        &planned,
        &folders,
        "0123456789abcdef0123456789abcdef",
        &|| true,
    );
    assert_eq!(writes.applied, Vec::<WorkspacePath>::new());
    assert!(matches!(
        writes.blocked.map(|blocked| blocked.stop),
        Some(Stop::Cancelled)
    ));
    assert_eq!(writes.made, Vec::<WorkspacePath>::new());
    assert!(!present(&dir.path().join("src")));
}

#[test]
fn a_folder_that_appears_after_the_plan_stops_the_change_and_keeps_only_that_folder() {
    let dir = tempfile::tempdir().expect("a folder");
    let root = Root::open(dir.path()).expect("the workspace");
    let (planned, folders) = created_in_new_folders();
    make_folder(&dir.path().join("src/new/deep"));
    let writes = write_each(
        &root,
        &planned,
        &folders,
        "0123456789abcdef0123456789abcdef",
        &|| false,
    );
    assert_eq!(writes.applied, Vec::<WorkspacePath>::new());
    let blocked = writes
        .blocked
        .expect("the existing folder stops the change");
    assert_eq!(blocked.file.as_str(), "src");
    assert!(matches!(blocked.stop, Stop::Changed));
    assert_eq!(writes.made, Vec::<WorkspacePath>::new());
    assert!(
        present(&dir.path().join("src/new/deep")),
        "the folder another process made is kept"
    );
}
