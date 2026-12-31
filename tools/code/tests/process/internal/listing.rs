//! What keeps the walk of a workspace, and what ends it: another entry of a folder, or another rule
//! of Git.

use std::fs;
use std::path::Path;

use super::{LISTINGS, entries_at};
use crate::matching_process::write;

/// The files that a walk finds a minute after every write of a test.
fn listed(root: &Path) -> Vec<String> {
    entries_at(root, || Some(now() + 60))
        .into_iter()
        .map(|entry| entry.expect("an entry"))
        .filter(|entry| entry.file_type().is_some_and(|kind| !kind.is_dir()))
        .map(|entry| {
            let path = entry
                .path()
                .strip_prefix(root)
                .expect("a file of the workspace");
            path.to_str().expect("a name").to_owned()
        })
        .collect()
}

fn now() -> i64 {
    ait_process::clock::wall_clock()
        .expect("a clock")
        .0
        .unix_seconds()
}

fn is_kept(root: &Path) -> bool {
    LISTINGS.get(root).is_some_and(|kept| kept.is_current())
}

/// What changes, how, and a file that only the walk after it finds.
type Change<'a> = (&'a str, &'a dyn Fn(), &'a [&'a str]);

/// Each change ends the walk that was kept before it. The text of a file is not a part of the walk.
fn each_ends_the_walk(root: &Path, changes: &[Change<'_>]) {
    for (change, apply, appears) in changes {
        let before = listed(root);
        write(root, "src/a.ts", change);
        assert!(is_kept(root), "nothing changed before {change}");
        assert_eq!(listed(root), before);
        apply();
        assert!(!is_kept(root), "{change} ends the walk");
        let after = listed(root);
        assert_ne!(after, before, "{change}");
        for file in *appears {
            let found = after.iter().any(|found| found == file);
            assert!(found, "{change}: {after:?}");
        }
    }
}

#[test]
fn a_walk_is_kept_until_an_entry_of_a_folder_changes() {
    let root = tempfile::tempdir().expect("a workspace");
    let root = root.path();
    write(root, "src/a.ts", "");
    let add = || write(root, "src/deep/b.ts", "");
    let rename = || fs::rename(root.join("src/deep"), root.join("src/moved")).expect("renamed");
    let delete = || fs::remove_dir_all(root.join("src/moved")).expect("deleted");
    each_ends_the_walk(
        root,
        &[
            ("a new folder", &add, &["src/deep/b.ts"]),
            ("a renamed folder", &rename, &["src/moved/b.ts"]),
            ("a deleted folder", &delete, &[]),
        ],
    );
    assert_eq!(listed(root), ["src/a.ts"]);
}

#[test]
fn a_walk_is_kept_until_a_rule_of_git_changes() {
    let above = tempfile::tempdir().expect("a folder above");
    let root = &above.path().join("work");
    write(root, "src/a.ts", "");
    write(root, "src/deep/b.ts", "");
    write(root, "own/.gitignore", "made\n");
    write(root, "own/made/c.ts", "");
    fs::create_dir_all(root.join(".git/info")).expect("a repository");
    let folder = || write(root, "own/.gitignore", "");
    let repository = || write(root, ".git/info/exclude", "deep\n");
    let outside = || write(above.path(), ".gitignore", "own\n");
    each_ends_the_walk(
        root,
        &[
            ("a rule of a folder", &folder, &["own/made/c.ts"]),
            ("a rule of the repository", &repository, &[]),
            ("a rule above the workspace", &outside, &[]),
        ],
    );
    assert_eq!(listed(root), ["src/a.ts"]);
}

#[test]
fn a_walk_of_a_folder_that_changed_a_moment_ago_is_not_kept() {
    let root = tempfile::tempdir().expect("a workspace");
    write(root.path(), "a.ts", "");
    assert_eq!(entries_at(root.path(), || Some(now())).len(), 2);
    assert!(!is_kept(root.path()));
}
