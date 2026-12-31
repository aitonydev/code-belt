use super::{OsStr, area, fs, sweep};
use crate::cache::prepare_index_folder;
use std::time::{Duration, SystemTime};

#[test]
fn inventory_counts_nested_files_once_and_ignores_links() {
    use std::os::unix::fs::symlink;
    let root = tempfile::tempdir().unwrap();
    let first = root.path().join("first");
    let second = root.path().join("second");
    fs::create_dir_all(first.join("deep")).unwrap();
    fs::create_dir(&second).unwrap();
    fs::write(first.join("deep/object"), b"abc").unwrap();
    fs::write(first.join("a"), b"12").unwrap();
    symlink(&first, second.join("link")).unwrap();
    symlink(&second, root.path().join("alias")).unwrap();
    let measured = area(root.path(), OsStr::new("first"));
    assert_eq!(measured.len(), 2);
    let kept = measured.iter().find(|b| b.kept).unwrap();
    assert_eq!(kept.bytes, 5);
    assert!(kept.newest.is_some());
    let other = measured.iter().find(|b| !b.kept).unwrap();
    assert_eq!((other.bytes, other.newest), (0, None));
}

/// The sweep of another process, a day later and with room for nothing.
#[test]
fn a_folder_in_use_outlives_every_sweep_and_goes_once_nobody_holds_it() {
    let [home, live, deleted] = [(); 3].map(|()| tempfile::tempdir().expect("a folder"));
    let [of_live, of_deleted] =
        [&live, &deleted].map(|root| prepare_index_folder(home.path(), root.path()).expect("a prepared folder"));
    drop(deleted);
    let sweep = || {
        let later = SystemTime::now() + Duration::from_hours(24);
        sweep(home.path(), OsStr::new("another"), 0, later);
        [&of_live.path, &of_deleted.path].map(|path| path.exists())
    };
    assert_eq!(sweep(), [true, true]);

    let paths = [of_live, of_deleted].map(|folder| folder.path);
    let later = SystemTime::now() + Duration::from_hours(24);
    super::sweep(home.path(), OsStr::new("another"), 0, later);
    assert!(paths.iter().all(|path| !path.exists()));
}
