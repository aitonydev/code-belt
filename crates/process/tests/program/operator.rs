//! Admission of an operator executable, through the public API of the crate. Each test uses its
//! own temporary folders; a refused admission never reaches the version check.

use std::fs;
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;

use ait_core::program::Sha256;
use ait_process::program::{AdmissionError, AdmittedExecutable, OperatorExecutable, Store};

/// The SHA-256 of the bytes `abc`, the RFC 6234 test vector.
const ABC: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

fn digest(text: &str) -> Sha256 {
    Sha256::new(text).expect("a valid digest")
}

/// Admits the source into the store and returns the refusal, which each refusal test expects.
fn refused(store_root: &Path, source: &Path, why: &str) -> AdmissionError {
    let request = OperatorExecutable::new(source, digest(ABC)).expect("absolute source");
    Store::at(store_root)
        .admit_operator_executable(&request)
        .expect_err(why)
}

/// A temporary folder beneath a folder of this user that no other user or group can write. The store's
/// ancestors must pass the trust rule on every host, and the system temporary folder does not: it is
/// writable by all users, or shared with a group.
pub(super) fn private_tempdir() -> tempfile::TempDir {
    let home = std::env::var_os("HOME").expect("a home folder for the proofs");
    let parent = PathBuf::from(home)
        .join(".cache")
        .join("ait-release-proofs");
    fs::create_dir_all(&parent).expect("proof folder");
    fs::set_permissions(&parent, fs::Permissions::from_mode(0o700)).expect("private proof folder");
    let folder = tempfile::Builder::new()
        .tempdir_in(&parent)
        .expect("temporary folder");
    // The creation mode follows the umask, which can leave a group bit; the proof's own folder is private.
    fs::set_permissions(folder.path(), fs::Permissions::from_mode(0o700)).expect("private temporary folder");
    folder
}

/// A source and a store in one temporary folder, so a test can inspect both.
fn fixture(bytes: &[u8]) -> (tempfile::TempDir, PathBuf, PathBuf) {
    let root = private_tempdir();
    let source = root.path().join("source-code");
    fs::write(&source, bytes).expect("source executable");
    let store_root = root.path().join("store");
    (root, source, store_root)
}

fn placed_under(store_root: &Path) -> bool {
    store_root.join("operator").exists()
}

/// Admits the source into the store under the digest of `abc`, which the source must have.
fn admit(store_root: &Path, source: &Path) -> AdmittedExecutable {
    let request = OperatorExecutable::new(source, digest(ABC)).expect("absolute source");
    Store::at(store_root)
        .admit_operator_executable(&request)
        .expect("digest matches")
}

/// A folder named `name` beneath `parent` with the group write bit set, as a shared folder is.
#[cfg(unix)]
fn group_writable_folder(parent: &Path, name: &str) -> PathBuf {
    let folder = parent.join(name);
    fs::create_dir(&folder).expect("shared folder");
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o770)).expect("group writable");
    folder
}

/// Admits `abc` into a fresh store and then gives the admitted copy `mode`, which a test uses to
/// make the copy writable by others or by its owner. The temporary folder is returned to keep it alive.
#[cfg(unix)]
fn admitted_with_mode(mode: u32) -> (tempfile::TempDir, PathBuf, PathBuf, AdmittedExecutable) {
    let (root, source, store_root) = fixture(b"abc");
    let admitted = admit(&store_root, &source);
    fs::set_permissions(admitted.path(), fs::Permissions::from_mode(mode)).expect("set the copy's mode");
    (root, source, store_root, admitted)
}

#[test]
fn an_executable_with_the_named_digest_is_admitted_as_a_read_only_copy() {
    let (_root, source, store_root) = fixture(b"abc");
    let admitted = admit(&store_root, &source);
    assert_eq!(fs::read(admitted.path()).expect("admitted copy"), b"abc");
    assert!(
        admitted.path().starts_with(&store_root),
        "the copy lives in the store"
    );
    assert_ne!(
        admitted.path(),
        source,
        "the source is never the path that runs"
    );
    #[cfg(unix)]
    {
        let mode = fs::metadata(admitted.path())
            .expect("metadata")
            .permissions()
            .mode();
        assert_eq!(
            mode & 0o777,
            0o500,
            "the admitted copy is read-only and executable by its owner"
        );
    }
}

#[test]
fn a_digest_mismatch_is_refused_and_places_nothing() {
    let (_root, source, store_root) = fixture(b"not abc");
    let store = Store::at(&store_root);
    let request = OperatorExecutable::new(&source, digest(ABC)).expect("absolute source");
    let error = store
        .admit_operator_executable(&request)
        .expect_err("digest mismatch");
    assert!(matches!(error, AdmissionError::Digest { .. }), "{error:?}");
    assert!(
        !placed_under(&store_root),
        "a refused source leaves nothing in the store"
    );
}

#[test]
fn replacing_the_source_after_admission_leaves_the_copy_and_is_checked_again() {
    let (_root, source, store_root) = fixture(b"abc");
    let admitted = admit(&store_root, &source);
    fs::write(&source, b"replaced").expect("replace the source");
    assert_eq!(
        fs::read(admitted.path()).expect("copy"),
        b"abc",
        "the copy is unchanged"
    );
    let request = OperatorExecutable::new(&source, digest(ABC)).expect("absolute source");
    let again = Store::at(&store_root)
        .admit_operator_executable(&request)
        .expect_err("the source changed");
    assert!(matches!(again, AdmissionError::Digest { .. }), "{again:?}");
}

#[test]
fn a_folder_is_refused_as_not_a_regular_file() {
    let root = private_tempdir();
    let folder = root.path().join("not-a-file");
    fs::create_dir(&folder).expect("folder");
    let store_root = root.path().join("store");
    let store = Store::at(&store_root);
    let request = OperatorExecutable::new(&folder, digest(ABC)).expect("absolute source");
    let error = store
        .admit_operator_executable(&request)
        .expect_err("a folder");
    assert!(matches!(error, AdmissionError::NotRegular(_)), "{error:?}");
    assert!(!placed_under(&store_root));
}

#[test]
fn a_relative_source_is_refused_before_anything_is_read() {
    let error = OperatorExecutable::new(Path::new("bin/code"), digest(ABC)).expect_err("relative");
    assert!(matches!(error, AdmissionError::NotAbsolute(_)), "{error:?}");
}

#[test]
fn a_verified_copy_is_reused_and_a_tampered_copy_is_refused_before_any_version_check() {
    let (_root, source, store_root) = fixture(b"abc");
    let first = admit(&store_root, &source);
    let second = admit(&store_root, &source);
    assert_eq!(
        first.path(),
        second.path(),
        "a verified entry is reused, not replaced"
    );
    #[cfg(unix)]
    {
        let folder = first.path().parent().expect("digest folder");
        let mode = fs::metadata(folder).expect("folder").permissions().mode();
        assert_eq!(
            mode & 0o777,
            0o700,
            "the digest folder is private to its owner"
        );
    }
    fs::set_permissions(first.path(), fs::Permissions::from_mode(0o700)).expect("make writable");
    fs::write(first.path(), b"tampered").expect("tamper with the copy");
    let error = first.check_version("0.0.0").expect_err("the copy changed");
    assert!(matches!(error, AdmissionError::Changed(_)), "{error:?}");
}

#[cfg(unix)]
#[test]
fn a_store_root_that_is_a_symbolic_link_is_resolved_once_and_the_copy_is_placed_at_the_resolved_path() {
    let (root, source, store_root) = fixture(b"abc");
    let real = root.path().join("real-store");
    fs::create_dir(&real).expect("real folder");
    fs::set_permissions(&real, fs::Permissions::from_mode(0o700)).expect("private folder");
    std::os::unix::fs::symlink(&real, &store_root).expect("symlinked store root");
    let request = OperatorExecutable::new(&source, digest(ABC)).expect("absolute source");
    let admitted = Store::at(&store_root)
        .admit_operator_executable(&request)
        .expect("admitted at the resolved store");
    let resolved = real.canonicalize().expect("resolved folder");
    assert!(
        admitted.path().starts_with(&resolved),
        "the launch path is the resolved one, not the link: {}",
        admitted.path().display()
    );
    assert_eq!(fs::read(admitted.path()).expect("copy"), b"abc");
}

#[cfg(unix)]
#[test]
fn a_group_writable_store_root_is_refused_before_anything_is_placed() {
    let (_root, source, store_root) = fixture(b"abc");
    fs::create_dir(&store_root).expect("store root");
    fs::set_permissions(&store_root, fs::Permissions::from_mode(0o770)).expect("group writable");
    let error = refused(&store_root, &source, "a group-writable store root");
    assert!(
        matches!(error, AdmissionError::Untrusted { .. }),
        "{error:?}"
    );
    assert!(
        !placed_under(&store_root),
        "nothing is placed in an untrusted store"
    );
}

#[test]
fn a_relative_store_root_is_refused_and_nothing_is_created() {
    let (_root, source, _store_root) = fixture(b"abc");
    let relative = format!("relative-store-{}", std::process::id());
    let request = OperatorExecutable::new(&source, digest(ABC)).expect("absolute source");
    let error = Store::at(&relative)
        .admit_operator_executable(&request)
        .expect_err("a relative store root");
    assert!(
        matches!(error, AdmissionError::Untrusted { .. }),
        "{error:?}"
    );
    assert!(
        !Path::new(&relative).exists(),
        "nothing is created at the relative root"
    );
}

#[cfg(unix)]
#[test]
fn re_admission_over_a_tampered_entry_is_refused_and_the_entry_survives_unchanged() {
    let (_root, source, store_root, admitted) = admitted_with_mode(0o700);
    let entry = admitted.path().to_owned();
    fs::write(&entry, b"tampered").expect("tamper with the entry");
    let error = refused(&store_root, &source, "a tampered entry");
    assert!(matches!(error, AdmissionError::Changed(_)), "{error:?}");
    assert_eq!(
        fs::read(&entry).expect("entry"),
        b"tampered",
        "the tampered entry is not replaced"
    );
}

#[cfg(unix)]
#[test]
fn a_symbolic_link_named_as_the_source_is_refused_and_nothing_is_placed() {
    let (root, source, store_root) = fixture(b"abc");
    let link = root.path().join("linked-source");
    std::os::unix::fs::symlink(&source, &link).expect("symlinked source");
    let request = OperatorExecutable::new(&link, digest(ABC)).expect("absolute source");
    let error = Store::at(&store_root)
        .admit_operator_executable(&request)
        .expect_err("a symbolic link");
    assert!(
        matches!(error, AdmissionError::Unreadable { .. }),
        "{error:?}"
    );
    assert!(!placed_under(&store_root), "nothing is placed for a link");
}

#[cfg(unix)]
#[test]
fn a_pipe_named_as_the_source_is_refused_without_blocking() {
    let root = private_tempdir();
    let source = root.path().join("pipe");
    let made = std::process::Command::new("mkfifo")
        .arg(&source)
        .status()
        .expect("mkfifo runs");
    assert!(made.success(), "mkfifo made a pipe");
    let store = Store::at(root.path().join("store"));
    let request = OperatorExecutable::new(&source, digest(ABC)).expect("absolute source");
    let (sender, receiver) = mpsc::channel();
    std::thread::spawn(move || {
        let outcome = store.admit_operator_executable(&request).err();
        let _ = sender.send(outcome);
    });
    let outcome = receiver
        .recv_timeout(Duration::from_secs(10))
        .expect("admission returned: it did not block on the pipe");
    assert!(
        matches!(outcome, Some(AdmissionError::NotRegular(_))),
        "{outcome:?}"
    );
}

#[cfg(unix)]
#[test]
fn a_group_writable_ancestor_of_the_store_root_is_refused_before_anything_is_placed() {
    let root = private_tempdir();
    let shared = group_writable_folder(root.path(), "shared");
    let store_root = shared.join("store");
    let source = root.path().join("source-code");
    fs::write(&source, b"abc").expect("source executable");
    let error = refused(&store_root, &source, "a group-writable ancestor");
    assert!(
        matches!(error, AdmissionError::Untrusted { .. }),
        "{error:?}"
    );
    assert!(
        !store_root.exists(),
        "nothing is created beneath a shared folder"
    );
}

#[cfg(unix)]
#[test]
fn a_symbolic_ancestor_into_a_group_writable_folder_is_refused_because_its_destination_is_checked() {
    let root = private_tempdir();
    let shared = group_writable_folder(root.path(), "shared");
    let real = shared.join("real");
    fs::create_dir(&real).expect("real folder");
    fs::set_permissions(&real, fs::Permissions::from_mode(0o700)).expect("private folder");
    let link = root.path().join("link");
    std::os::unix::fs::symlink(&real, &link).expect("symbolic ancestor");
    let store_root = link.join("store");
    let source = root.path().join("source-code");
    fs::write(&source, b"abc").expect("source executable");
    let error = refused(
        &store_root,
        &source,
        "the link resolves into a group-writable folder",
    );
    assert!(
        matches!(error, AdmissionError::Untrusted { .. }),
        "{error:?}"
    );
    assert!(
        !real.join("store").exists(),
        "nothing is placed through the link"
    );
}

#[cfg(unix)]
#[test]
fn a_copy_that_others_can_write_is_refused_even_when_its_bytes_match() {
    for mode in [0o720, 0o702] {
        let (_root, source, store_root, admitted) = admitted_with_mode(mode);
        let entry = admitted.path().to_owned();
        let error = refused(&store_root, &source, "a copy that others can write");
        assert!(
            matches!(error, AdmissionError::Changed(_)),
            "mode {mode:o}: {error:?}"
        );
        assert!(
            admitted.verify().is_err(),
            "mode {mode:o}: verification refuses it too"
        );
        assert_eq!(
            fs::read(&entry).expect("entry"),
            b"abc",
            "the copy is left in place"
        );
    }
}
