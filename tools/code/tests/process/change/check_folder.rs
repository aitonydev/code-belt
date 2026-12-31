//! The build folder of the Rust check of a change. The check builds in a folder of the user's cache,
//! one for each workspace, and never in the Cargo home. Each test gives its call a cache of its own
//! inside its state folder, so no check writes into the cache of the user.

use std::path::{Path, PathBuf};

use serde_json::Value;

use super::{call, digests};
use crate::asking::{command, path_with_tsrs, text};
use crate::keys::make_fixture;

/// A rewrite that changes one call and keeps the fixture compiling, so the check it runs passes.
/// A rewrite starts no language server, so the check is the only part of the call that uses the cache.
const PARENTHESISE: [&str; 10] = [
    "change",
    "rewrite",
    "--language",
    "rust",
    "--pattern",
    "helper($ARG)",
    "--replacement",
    "(helper($ARG))",
    "--apply",
    "--json",
];

/// The build folder of the check of `workspace` under `cache`: the check folder inside the folder
/// whose record names the workspace.
fn check_folder_in(cache: &Path, workspace: &Path) -> Option<PathBuf> {
    std::fs::read_dir(cache.join("code-belt/rust-analyzer"))
        .ok()?
        .flatten()
        .map(|folder| folder.path())
        .find(|folder| {
            std::fs::read_to_string(folder.join("workspace")).is_ok_and(|recorded| Path::new(&recorded) == workspace)
        })
        .map(|folder| folder.join("check"))
}

/// Whether a file under `folder`, or under one of its folders, contains `needle`.
fn holds_bytes(folder: &Path, needle: &[u8]) -> bool {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return false;
    };
    entries.flatten().any(|entry| {
        let path = entry.path();
        if path.is_dir() {
            holds_bytes(&path, needle)
        } else {
            std::fs::read(&path).is_ok_and(|bytes| bytes.windows(needle.len()).any(|at| at == needle))
        }
    })
}

#[test]
fn a_rust_check_builds_in_the_test_cache_and_never_in_the_cargo_home() {
    let root = make_fixture("rust");
    let workspace = std::fs::canonicalize(root.path()).expect("the fixture folder");
    let state = tempfile::tempdir().expect("a state folder");

    let output = call(root.path(), state.path(), &PARENTHESISE, None, &[]);

    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert!(
        !holds_bytes(
            &state.path().join("cargo/build"),
            workspace.as_os_str().as_encoded_bytes()
        ),
        "the check built in the Cargo home"
    );
    let build =
        check_folder_in(&state.path().join("cache"), &workspace).expect("the check recorded its workspace in the test cache");
    assert!(
        build.join("debug").is_dir(),
        "the check built nothing in {}",
        build.display()
    );
}

#[test]
fn a_rust_check_collects_the_folder_of_a_deleted_workspace_and_keeps_the_live_one() {
    let state = tempfile::tempdir().expect("a state folder");
    let cache = state.path().join("cache");
    let deleted = make_fixture("rust");
    let deleted_path = std::fs::canonicalize(deleted.path()).expect("the deleted workspace");
    let first = call(deleted.path(), state.path(), &PARENTHESISE, None, &[]);
    assert_eq!(first.status.code(), Some(0), "{first:?}");
    assert!(
        check_folder_in(&cache, &deleted_path).is_some(),
        "the first check built no folder"
    );
    drop(deleted);
    let live = make_fixture("rust");
    let live_path = std::fs::canonicalize(live.path()).expect("the live workspace");

    let second = call(live.path(), state.path(), &PARENTHESISE, None, &[]);

    assert_eq!(second.status.code(), Some(0), "{second:?}");
    assert!(
        check_folder_in(&cache, &deleted_path).is_none(),
        "the folder of the deleted workspace was kept"
    );
    assert!(
        check_folder_in(&cache, &live_path).is_some(),
        "the folder of the live workspace was removed"
    );
}

#[test]
fn a_rust_check_without_a_cache_folder_is_not_run_and_writes_nothing() {
    let root = make_fixture("rust");
    let state = tempfile::tempdir().expect("a state folder");
    let before = digests(root.path());

    let output = command()
        .env_remove("XDG_CACHE_HOME")
        .env_remove("HOME")
        .env("XDG_STATE_HOME", state.path())
        .env("PATH", path_with_tsrs())
        .args(PARENTHESISE)
        .arg("--workspace")
        .arg(root.path())
        .output()
        .expect("run code");

    let answer: Value = serde_json::from_slice(&output.stdout).expect("one line of JSON");
    assert_eq!(output.status.code(), Some(3), "{answer}");
    let why = &answer["refusal"]["why"];
    assert_eq!(why["kind"], "check_not_run", "{answer}");
    assert!(text(&why["output"]).contains("XDG_CACHE_HOME"), "{answer}");
    assert_eq!(
        digests(root.path()),
        before,
        "a check that did not run wrote a file"
    );
}
