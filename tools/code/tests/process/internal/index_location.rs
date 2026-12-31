use std::path::PathBuf;

use crate::cache::prospective;
use crate::index::Writer;

use super::database_for;

#[test]
fn prospective_cache_location_resolves_links_without_creating_the_missing_tail() {
    let root = tempfile::tempdir().expect("cache location workspace");
    std::fs::create_dir(root.path().join("real")).expect("existing prefix");
    std::os::unix::fs::symlink("real", root.path().join("alias")).expect("a linked prefix");
    let requested = root.path().join("alias/nested/index");
    assert_eq!(
        prospective(&requested),
        Some(
            root.path()
                .canonicalize()
                .expect("the real root")
                .join("real/nested/index")
        )
    );
    assert!(!requested.exists());
    assert!(!root.path().join("real/nested").exists());
}

#[test]
fn prospective_cache_location_refuses_other_errors_and_invalid_paths() {
    let root = tempfile::tempdir().expect("cache location workspace");
    std::fs::write(root.path().join("file"), "not a directory").expect("an obstructing file");
    std::os::unix::fs::symlink("loop", root.path().join("loop")).expect("a link loop");
    for path in [
        root.path().join("file/nested/index"),
        root.path().join("loop/nested/index"),
        root.path().join("../outside"),
        PathBuf::from("relative/cache"),
    ] {
        assert_eq!(prospective(&path), None, "{}", path.display());
    }
}

#[test]
fn a_new_index_removes_the_index_of_a_workspace_that_is_gone() {
    let folder = tempfile::tempdir().expect("a temporary folder");
    let (home, gone, live) = (
        folder.path().join("index"),
        folder.path().join("gone"),
        folder.path().join("live"),
    );
    for root in [&gone, &live] {
        std::fs::create_dir(root).expect("a workspace");
    }
    drop(Writer::of_workspace(&home, &gone).expect("the first index"));
    assert!(database_for(&home, &gone).exists());
    std::fs::remove_dir(&gone).expect("the workspace is deleted");

    drop(Writer::of_workspace(&home, &live).expect("the second index"));

    assert!(!database_for(&home, &gone).exists());
    assert!(database_for(&home, &live).exists());
}
