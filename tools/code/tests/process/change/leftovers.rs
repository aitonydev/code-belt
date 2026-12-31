//! `change recover` clears the staging files that an interrupted change or recovery left beside a file
//! of its receipt. A leftover that holds bytes the receipt names is removed, so it never blocks a
//! recovery. A leftover that holds other bytes may hold a save, so it is kept, and the recovery is
//! refused before any write. The names are the names the code creates: `.code-<receipt>-<index>.tmp`
//! for a change and `.code-recover-<receipt>-<index>.tmp` for a recovery. The bytes that each test
//! plants are the bytes an interrupted run would have written, taken from the snapshots of the test.

use std::path::{Path, PathBuf};

use super::{applied_fixture, digests, recover, recover_successfully};

const FILE: &str = "src/lib.rs";

/// Writes a leftover named `name` in the folder of `file`, and returns its path.
fn leftover(root: &Path, file: &str, name: &str, bytes: &[u8]) -> PathBuf {
    let path = root.join(file).parent().expect("a folder").join(name);
    std::fs::write(&path, bytes).expect("the leftover");
    path
}

#[test]
fn recovery_removes_both_staging_names_when_their_bytes_match_the_receipt() {
    let (root, state, original, receipt) = applied_fixture();
    let earlier = original.get(FILE).expect("the earlier bytes of the file");
    let changed = std::fs::read(root.path().join(FILE)).expect("the changed file");
    let paths = [
        (format!(".code-{receipt}-0.tmp"), changed.as_slice()),
        (format!(".code-recover-{receipt}-0.tmp"), earlier.as_slice()),
    ]
    .map(|(name, bytes)| leftover(root.path(), FILE, &name, bytes));

    recover_successfully(root.path(), state.path(), &receipt);
    for path in paths {
        assert!(
            !path.exists(),
            "the staging file {} is removed",
            path.display()
        );
    }
    assert_eq!(digests(root.path()), original, "the earlier bytes are back");
}

#[test]
fn a_leftover_that_holds_other_bytes_is_kept_and_refuses_the_recovery() {
    let (root, state, _, receipt) = applied_fixture();
    let other: &[u8] = b"a save that another writer made\n";
    let path = leftover(root.path(), FILE, &format!(".code-{receipt}-0.tmp"), other);
    let before = digests(root.path());
    let (code, answer) = recover(root.path(), state.path(), &receipt);
    assert_eq!(code, Some(3), "{answer}");
    assert_eq!(answer["kind"], "refused", "{answer}");
    assert_eq!(
        std::fs::read(&path).expect("the leftover"),
        other,
        "the other bytes are kept"
    );
    assert_eq!(digests(root.path()), before, "nothing is written");
}
