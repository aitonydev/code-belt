use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use super::sweep::{Built, removals};
use super::{BUDGET_BYTES, resolve};

#[test]
fn the_xdg_cache_folder_wins_over_the_home_folder() {
    assert_eq!(
        resolve(Some("/xdg".into()), Some("/home/u".into())),
        Some(PathBuf::from("/xdg"))
    );
}

#[test]
fn the_home_cache_folder_is_the_fallback() {
    assert_eq!(
        resolve(None, Some("/home/u".into())),
        Some(PathBuf::from("/home/u/.cache"))
    );
}

#[test]
fn no_folder_when_neither_is_set() {
    assert_eq!(resolve(None, None), None);
}

/// A time of the tests, given in seconds after the Unix epoch. No clock of the host is read.
fn at(seconds: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(seconds)
}

/// A measured folder of a recorded workspace that still exists, written at `written`.
fn built(name: &str, bytes: u64, written: u64) -> Built {
    Built {
        path: PathBuf::from(name),
        bytes,
        newest: Some(at(written)),
        workspace: Some(PathBuf::from(format!("/work/{name}"))),
        gone: false,
        kept: false,
    }
}

fn names(removed: &[&Built]) -> Vec<String> {
    removed
        .iter()
        .map(|built| built.path.display().to_string())
        .collect()
}

#[test]
fn a_folder_whose_workspace_is_gone_is_removed_and_a_live_one_is_kept() {
    let gone = Built { gone: true, ..built("gone", 1, 0) };
    let area = [gone, built("live", 1, 0)];

    let removed = removals(&area, BUDGET_BYTES, at(1_000_000));

    assert_eq!(names(&removed), ["gone"]);
}

#[test]
fn over_the_budget_the_least_recently_written_folder_goes_first_and_the_sweep_stops_there() {
    let area = [built("older", 6 * 1024, 0), built("newer", 6 * 1024, 5_000)];

    let removed = removals(&area, 10 * 1024, at(10_000));

    assert_eq!(names(&removed), ["older"]);
}

#[test]
fn a_folder_written_within_ten_minutes_is_kept_even_over_the_budget() {
    let area = [
        built("first", 6 * 1024, 9_500),
        built("second", 6 * 1024, 9_700),
    ];

    let removed = removals(&area, 1024, at(10_000));

    assert!(removed.is_empty(), "{:?}", names(&removed));
}

#[test]
fn a_folder_exactly_ten_minutes_old_may_be_removed() {
    let area = [built("edge", 1, 400)];

    let removed = removals(&area, 0, at(1_000));

    assert_eq!(names(&removed), ["edge"]);
}

#[test]
fn the_folder_being_prepared_and_a_folder_with_no_workspace_are_never_removed() {
    let kept = Built { kept: true, ..built("prepared", 6 * 1024, 0) };
    let unrecorded = Built { workspace: None, ..built("unrecorded", 6 * 1024, 0) };
    let area = [kept, unrecorded];

    let removed = removals(&area, 1024, at(1_000_000));

    assert!(removed.is_empty(), "{:?}", names(&removed));
}

#[test]
fn a_gone_folder_counts_towards_the_budget_only_until_it_is_removed() {
    let gone = Built { gone: true, ..built("gone", 6 * 1024, 0) };
    let area = [gone, built("old", 6 * 1024, 0)];

    let removed = removals(&area, 6 * 1024, at(1_000_000));

    assert_eq!(names(&removed), ["gone"]);
}
