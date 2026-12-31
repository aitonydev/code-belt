//! The folder of the service: created with mode 0700, and refused when another user owns it or when a
//! group or every user can write it. The effective user is passed in, so a test can name a foreign
//! owner without running as root.

use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
use std::path::Path;

use super::{check_owned, default_folder, make};

/// A temporary folder of this user with `mode`, and the user that owns it.
fn folder_with_mode(mode: u32) -> (tempfile::TempDir, u32) {
    let dir = tempfile::tempdir().expect("a temporary folder");
    fs::set_permissions(dir.path(), fs::Permissions::from_mode(mode)).expect("the mode");
    let owner = fs::metadata(dir.path()).expect("the folder").uid();
    (dir, owner)
}

/// The permission bits of `path`, read by a helper so that the test itself reads no file.
fn mode_of(path: &Path) -> u32 {
    fs::metadata(path).expect("the folder").permissions().mode()
}

/// The refusal names the folder, so that the caller can say which folder to remove.
fn names(refusal: &ait_core::Missing, folder: &Path) -> bool {
    refusal.what.contains(&folder.display().to_string())
}

#[test]
fn a_folder_this_user_owns_and_no_one_else_writes_is_accepted() {
    let (dir, owner) = folder_with_mode(0o700);
    assert!(check_owned(dir.path(), owner).is_ok());
}

#[test]
fn a_folder_another_user_owns_is_refused_and_named() {
    let (dir, owner) = folder_with_mode(0o700);
    let refusal = check_owned(dir.path(), owner.wrapping_add(1)).expect_err("a folder of another user is refused");
    assert!(names(&refusal, dir.path()), "{}", refusal.what);
}

#[test]
fn a_group_writable_folder_is_refused_and_named() {
    let (dir, owner) = folder_with_mode(0o770);
    let refusal = check_owned(dir.path(), owner).expect_err("a group writable folder is refused");
    assert!(names(&refusal, dir.path()), "{}", refusal.what);
}

#[test]
fn a_world_writable_folder_is_refused_and_named() {
    let (dir, owner) = folder_with_mode(0o707);
    let refusal = check_owned(dir.path(), owner).expect_err("a world writable folder is refused");
    assert!(names(&refusal, dir.path()), "{}", refusal.what);
}

#[test]
fn a_link_in_place_of_the_folder_is_refused() {
    let (dir, owner) = folder_with_mode(0o700);
    let link = dir.path().join("link");
    symlink(dir.path(), &link).expect("a link to the folder");
    let refusal = check_owned(&link, owner).expect_err("a link is not the folder of the service");
    assert!(names(&refusal, &link), "{}", refusal.what);
}

#[test]
fn a_new_folder_is_created_with_mode_0700() {
    let parent = tempfile::tempdir().expect("a temporary folder");
    let folder = parent.path().join("keeper");
    make(&folder).expect("the folder is created");
    assert_eq!(mode_of(&folder) & 0o777, 0o700);
}

/// The folder of a caller whose environment holds `pairs`.
fn folder_of(pairs: &[(&str, &str)]) -> std::path::PathBuf {
    let environment = pairs
        .iter()
        .map(|(name, value)| ((*name).into(), (*value).into()));
    default_folder("image", Some("/run/user/1000".into()), environment)
}

#[test]
fn callers_whose_providers_would_start_the_same_servers_share_a_keeper() {
    let one = folder_of(&[
        ("PATH", "/usr/bin"),
        ("CODE_BELT_BASEDPYRIGHT_DIR", "/bundles/pyright"),
        ("TERM", "xterm"),
    ]);
    let other = folder_of(&[
        ("SHLVL", "3"),
        ("CODE_BELT_BASEDPYRIGHT_DIR", "/bundles/pyright"),
        ("PATH", "/usr/bin"),
    ]);
    assert_eq!(one, other);
    assert!(one.starts_with("/run/user/1000"), "{}", one.display());
}

#[test]
fn a_caller_with_a_bundle_location_never_reaches_the_keeper_of_a_caller_without_it() {
    let without = folder_of(&[("PATH", "/usr/bin")]);
    let with = folder_of(&[
        ("PATH", "/usr/bin"),
        ("CODE_BELT_BASEDPYRIGHT_DIR", "/bundles/pyright"),
    ]);
    let elsewhere = folder_of(&[
        ("PATH", "/usr/bin"),
        ("CODE_BELT_BASEDPYRIGHT_DIR", "/other/pyright"),
    ]);
    assert_ne!(without, with);
    assert_ne!(with, elsewhere);
}

#[test]
fn a_caller_with_another_search_path_or_toolchain_gets_a_keeper_of_its_own() {
    let base = folder_of(&[("PATH", "/usr/bin")]);
    assert_ne!(base, folder_of(&[("PATH", "/opt/go/bin:/usr/bin")]));
    assert_ne!(
        base,
        folder_of(&[("PATH", "/usr/bin"), ("JAVA_HOME", "/opt/jdk")])
    );
    // The pinned programs, and so the evidence they give, are found under the data folder.
    assert_ne!(
        base,
        folder_of(&[("PATH", "/usr/bin"), ("XDG_DATA_HOME", "/other/data")])
    );
    // The keeper's own folder is the explicit endpoint, never part of what names the default.
    assert_eq!(
        base,
        folder_of(&[("PATH", "/usr/bin"), ("CODE_BELT_KEEPER_DIR", "/somewhere")])
    );
}
