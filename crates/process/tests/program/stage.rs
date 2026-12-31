//! An admission removes the staging names that an interrupted admission left in the digest folder, when
//! the process that made them has ended. A name whose process still runs is kept: it may be in use.

use std::path::Path;
use std::process::Command;

use ait_core::program::Sha256;
use ait_process::program::{OperatorExecutable, Store};

use super::operator::private_tempdir;

/// The SHA-256 of the bytes `abc`, the RFC 6234 test vector, hand-written here as the expected digest.
const ABC: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

/// Admits the source at `source` into the store at `store_root`, under the digest of `abc`.
fn admit(store_root: &Path, source: &Path) {
    let request = OperatorExecutable::new(source, Sha256::new(ABC).expect("a digest")).expect("an absolute source");
    Store::at(store_root)
        .admit_operator_executable(&request)
        .expect("the source is admitted");
}

#[test]
fn an_admission_removes_a_staging_name_of_an_ended_process_and_keeps_a_live_one() {
    let root = private_tempdir();
    let source = root.path().join("source-code");
    std::fs::write(&source, b"abc").expect("the source");
    let store_root = root.path().join("store");
    admit(&store_root, &source);
    let folder = store_root.join("operator").join(ABC);

    // A child that has ended and been reaped: its process id names no running process now.
    let mut child = Command::new("true").spawn().expect("a child to end");
    let ended = child.id();
    child.wait().expect("the child is reaped");
    let stale = folder.join(format!(".stage-{ended}-0"));
    let live = folder.join(format!(".stage-{}-0", std::process::id()));
    std::fs::write(&stale, b"stale").expect("a staging name of an ended process");
    std::fs::write(&live, b"live").expect("a staging name of a live process");

    admit(&store_root, &source);

    assert!(!stale.exists(), "the name of the ended process is removed");
    assert!(live.exists(), "the name of the live process is kept");
}
