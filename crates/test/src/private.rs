//! The private folder of a test that gives a store or a program its ancestry (the feature `fs`).

use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
};

/// Makes a temporary folder for one test, in a folder of this user that no other user or group can write.
///
/// A store refuses a folder that another user or a group can write, and the system temporary folder is
/// one that they can. So the folder is made beneath `$HOME/.cache/ait-test-proofs`: that folder and the
/// temporary folder in it are each set to mode 0700, so that only this user can write them. The folders
/// above it are the user's own, and this function does not change them; on a host where `$HOME/.cache` is
/// writable by a group, a store refuses the folder, which is the behaviour a store must keep. The folder
/// is removed when the returned handle is dropped.
///
/// # Panics
///
/// Panics when `HOME` is not set or when a folder cannot be made or restricted: a test has no folder to use.
#[expect(
    clippy::expect_used,
    reason = "a test helper fails a test by panicking, as assert! does"
)]
#[must_use]
pub fn private_folder() -> tempfile::TempDir {
    let home = std::env::var_os("HOME").expect("a home folder for the test folders");
    let parent = PathBuf::from(home).join(".cache").join("ait-test-proofs");
    fs::create_dir_all(&parent).expect("the test folder beneath the home folder");
    restrict(&parent);
    let folder = tempfile::Builder::new()
        .tempdir_in(&parent)
        .expect("a temporary test folder");
    restrict(folder.path());
    folder
}

#[expect(
    clippy::expect_used,
    reason = "a test helper fails a test by panicking, as assert! does"
)]
fn restrict(folder: &Path) {
    fs::set_permissions(folder, fs::Permissions::from_mode(0o700)).expect("a private test folder");
}
