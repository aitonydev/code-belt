//! What a kept server is told of the files that changed, on real folders.

use std::path::Path;
use std::thread;
use std::time::Duration;

use lsp_types::FileChangeType;

use super::Disk;
use crate::provider::Language;

fn disk(root: &Path) -> Disk {
    Disk::of(root, Language::TypeScript.profile()).expect("tsrs is told of its files")
}

fn told(before: &Disk, root: &Path) -> Vec<(String, FileChangeType)> {
    disk(root)
        .changes_since(before, root)
        .expect("the same packages")
        .into_iter()
        .map(|(file, kind)| (file.as_str().to_owned(), kind))
        .collect()
}

#[test]
fn a_server_is_told_of_each_file_that_was_written_added_or_removed() {
    let folder = tempfile::tempdir().expect("a workspace");
    let root = folder.path();
    for name in ["kept.ts", "written.ts", "removed.ts"] {
        std::fs::write(root.join(name), "export const one = 1;\n").expect("a source file");
    }
    let before = disk(root);
    assert_eq!(told(&before, root), [], "nothing changed");

    // The same length, and as close to the first look as a test can write it.
    std::fs::write(root.join("written.ts"), "export const two = 2;\n").expect("another text");
    std::fs::write(root.join("added.ts"), "export {};\n").expect("a new file");
    std::fs::remove_file(root.join("removed.ts")).expect("a file less");
    assert_eq!(
        told(&before, root),
        [
            ("added.ts".to_owned(), FileChangeType::CREATED),
            ("written.ts".to_owned(), FileChangeType::CHANGED),
            ("removed.ts".to_owned(), FileChangeType::DELETED),
        ]
    );
}

#[test]
fn a_file_that_was_new_at_the_first_look_and_is_old_now_did_not_change() {
    let folder = tempfile::tempdir().expect("a workspace");
    let root = folder.path();
    std::fs::write(root.join("one.ts"), "export const one = 1;\n").expect("a source file");
    let before = disk(root);
    // A file is settled when it is older than two whole seconds.
    thread::sleep(Duration::from_millis(3_100));
    assert_eq!(told(&before, root), []);
}

#[test]
fn a_change_is_told_in_a_workspace_with_more_files_than_a_capture_reads() {
    let folder = tempfile::tempdir().expect("a workspace");
    let root = folder.path();
    for number in 0..20_001 {
        std::fs::write(root.join(format!("f{number}.ts")), "").expect("an empty file");
    }
    assert!(
        crate::workspace::capture(root, &|| false).is_none(),
        "past the bound of a capture"
    );
    let before = disk(root);
    std::fs::write(root.join("f7.ts"), "export {};\n").expect("a change");
    assert_eq!(
        told(&before, root),
        [("f7.ts".to_owned(), FileChangeType::CHANGED)]
    );
}
