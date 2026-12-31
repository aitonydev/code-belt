//! The build folders that a Rust question gives rust-analyzer. A test run keeps them out of the
//! real cache of the user, and a run collects the folder of a workspace that was deleted, while it
//! keeps the folders it cannot match to a workspace.

use std::path::{Path, PathBuf};
use std::process::Output;

use crate::asking::{code, command, path_with_tsrs};
use crate::keys::make_fixture;

/// The cache that the executable uses without the test's own: its variables read as the
/// executable reads them.
fn real_cache() -> PathBuf {
    std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".cache")))
        .expect("a real cache folder: XDG_CACHE_HOME or HOME")
}

/// Whether a build folder under `cache` records `workspace`. The record is exact, so only the
/// workspace of this test matches, whatever other tests and users of the cache have written.
fn has_build_folder_for(cache: &Path, workspace: &Path) -> bool {
    let Ok(folders) = std::fs::read_dir(cache.join("code-belt/rust-analyzer")) else {
        return false;
    };
    folders.flatten().any(|folder| {
        std::fs::read_to_string(folder.path().join("workspace")).is_ok_and(|recorded| Path::new(&recorded) == workspace)
    })
}

/// One `refs` question on a Rust workspace, with `cache` as the cache of the user.
fn refs_in(cache: &Path, workspace: &Path) -> Output {
    command()
        .env("XDG_CACHE_HOME", cache)
        .args(["refs", "src/lib.rs#helper", "--json", "--workspace"])
        .arg(workspace)
        .env("PATH", path_with_tsrs())
        .output()
        .expect("run code")
}

#[test]
fn a_rust_question_builds_in_the_test_cache_and_never_in_the_real_one() {
    let root = make_fixture("rust");
    let workspace = std::fs::canonicalize(root.path()).expect("the fixture folder");
    let workspace_target = workspace.join("target");
    std::fs::create_dir(&workspace_target).expect("an empty Cargo target folder");

    let output = code(root.path(), &["refs", "src/lib.rs#helper", "--json"]);

    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert!(
        std::fs::read_dir(&workspace_target)
            .expect("the Cargo target folder")
            .next()
            .is_none(),
        "the query wrote Cargo metadata into the workspace"
    );
    assert!(
        !has_build_folder_for(&real_cache(), &workspace),
        "the question built in the real cache of the user"
    );
    assert!(
        has_build_folder_for(&crate::asking::test_cache(), &workspace),
        "the question did not build in the test cache"
    );
    assert!(
        !crate::asking::test_cache().join("kache").exists(),
        "the run started a kache daemon in the test cache"
    );
}

#[test]
fn rust_show_loads_a_project_without_creating_its_missing_lockfile() {
    let root = make_fixture("rust");
    let lockfile = root.path().join("Cargo.lock");
    std::fs::remove_file(&lockfile).expect("remove the fixture lockfile");
    let output = code(root.path(), &["show", "src/lib.rs", "--json"]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let answer: serde_json::Value = serde_json::from_slice(&output.stdout).expect("show outcome");
    assert_eq!(answer["value"]["outline"]["file"], "src/lib.rs", "{answer}");
    assert!(!lockfile.exists());
    assert!(!root.path().join("target").exists());
}

#[test]
fn a_rust_question_refuses_an_analysis_cache_inside_its_workspace() {
    let root = make_fixture("rust");
    let inside = root.path().join("analysis");
    let output = refs_in(&inside, root.path());
    assert_eq!(output.status.code(), Some(3), "{output:?}");
    assert!(
        String::from_utf8_lossy(&output.stdout).contains("outside the workspace"),
        "{output:?}"
    );
    assert!(!inside.exists());
}

#[test]
fn a_run_collects_the_folder_of_a_deleted_workspace_and_keeps_every_other_folder() {
    let cache = tempfile::tempdir().expect("a cache folder of the test");
    let build_folders = cache.path().join("code-belt/rust-analyzer");
    let unrecorded = build_folders.join("unrecorded");
    std::fs::create_dir_all(&unrecorded).expect("a folder with no record");
    let stray = build_folders.join("stray");
    std::fs::create_dir_all(&stray).expect("a folder whose record names no folder of its own");
    // The record names a root that does not exist, which the name of the folder does not hash to:
    // the folder is kept, whatever the record says.
    let other_root = cache.path().join("another-root");
    std::fs::write(
        stray.join("workspace"),
        other_root.to_str().expect("a UTF-8 path"),
    )
    .expect("a record of another folder");
    let deleted = make_fixture("rust");
    let deleted_path = std::fs::canonicalize(deleted.path()).expect("the deleted workspace");
    let first = refs_in(cache.path(), deleted.path());
    assert_eq!(first.status.code(), Some(0), "{first:?}");
    assert!(
        has_build_folder_for(cache.path(), &deleted_path),
        "the first run did not build its folder"
    );
    drop(deleted);
    let live = make_fixture("rust");
    let live_path = std::fs::canonicalize(live.path()).expect("the live workspace");

    let second = refs_in(cache.path(), live.path());

    assert_eq!(second.status.code(), Some(0), "{second:?}");
    assert!(
        !has_build_folder_for(cache.path(), &deleted_path),
        "the folder of the deleted workspace was kept"
    );
    assert!(
        has_build_folder_for(cache.path(), &live_path),
        "the folder of the live workspace was removed"
    );
    assert!(unrecorded.is_dir(), "a folder with no record was removed");
    assert!(
        stray.is_dir(),
        "a folder with another folder's record was removed"
    );
    assert!(
        !cache.path().join("kache").exists(),
        "the run started a kache daemon in the test cache"
    );
}
