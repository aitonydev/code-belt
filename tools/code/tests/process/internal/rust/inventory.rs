//! Starting the Rust server leaves the checkout as it was. Cargo refuses a stale workspace lock
//! and reads a current one without a write.

use std::path::Path;
use std::time::Duration;

use crate::clock::Monotonic;
use crate::provider::{Language, Provider};
use crate::session::{NotStarted, SessionStartFailure};

use super::rust_fixture;

const BOUND: Duration = Duration::from_secs(120);

#[test]
fn a_workspace_with_a_stale_lock_file_is_refused_and_nothing_is_written() {
    let root = rust_fixture();
    let folder = root.path();
    let lockfile = folder.join("Cargo.lock");
    let before_lock = std::fs::read_to_string(&lockfile)
        .expect("the fixture has a lock file")
        .replace("0.0.0", "0.0.1");
    std::fs::write(&lockfile, &before_lock).expect("a stale workspace lock");
    let before = inventory(folder);
    let refused = Provider::start(
        folder,
        Language::Rust.profile(),
        BOUND,
        &|| false,
        &Monotonic,
    );
    let reason = match refused {
        Err(SessionStartFailure::BeforeStart(NotStarted::Failed(reason))) => reason,
        Err(SessionStartFailure::BeforeStart(NotStarted::Missing)) => {
            panic!("a stale lock file has a named refusal, not a missing program")
        }
        Err(SessionStartFailure::Started { detail, .. }) => {
            panic!("the provider cleanup was not verified: {detail}")
        }
        Ok(_) => panic!("the server started on a workspace with a stale lock file"),
    };
    assert!(reason.contains("Cargo.lock"), "{reason}");
    assert_eq!(
        inventory(folder),
        before,
        "the question changed the checkout"
    );
    assert_eq!(
        std::fs::read_to_string(lockfile).expect("the workspace lock remains"),
        before_lock
    );
    assert!(!folder.join("target").exists());
}

#[test]
fn a_current_lock_file_is_read_without_a_write() {
    let root = rust_fixture();
    let folder = root.path();
    let before = inventory(folder);
    let started = Provider::start(
        folder,
        Language::Rust.profile(),
        BOUND,
        &|| false,
        &Monotonic,
    );
    assert!(
        started.is_ok(),
        "the server did not start on a current workspace"
    );
    drop(started);
    assert_eq!(inventory(folder), before, "the server changed the checkout");
    assert!(!folder.join("target").exists());
}

#[test]
fn a_caller_rechecks_resolution_when_a_workspace_lockfile_appears() {
    use ait_core::Outcome;
    use code_contract::{Refs, Refusal};

    let root = rust_fixture();
    let lockfile = root.path().join("Cargo.lock");
    let stale = std::fs::read_to_string(&lockfile)
        .expect("the fixture lock")
        .replace("0.0.0", "0.0.1");
    std::fs::remove_file(&lockfile).expect("exercise external resolution");
    let code =
        crate::Code::open(&crate::Admission { workspace: root.path().to_path_buf(), sessions: crate::SessionPolicy::Call })
            .expect("admit the workspace");
    let request: Refs =
        serde_json::from_value(serde_json::json!({ "target": { "kind": "symbol", "file": "src/lib.rs", "name": ["helper"] } }))
            .expect("a question");
    assert!(matches!(
        code.refs(&request, || false),
        Outcome::Answered { .. }
    ));
    assert!(!lockfile.exists());
    std::fs::write(&lockfile, &stale).expect("a caller adds a workspace lock");
    let answer = code.refs(&request, || false);
    assert!(
        matches!(
            answer,
            Outcome::Refused { refusal: Refusal::ProviderFailed { .. } }
        ),
        "{answer:?}"
    );
    assert_eq!(
        std::fs::read_to_string(lockfile).expect("read local lock"),
        stale
    );
}

/// The paths of every file and folder under `folder`, sorted.
fn inventory(folder: &Path) -> Vec<String> {
    let mut found = Vec::new();
    let mut pending = vec![folder.to_path_buf()];
    while let Some(next) = pending.pop() {
        for entry in std::fs::read_dir(&next).expect("a folder of the checkout") {
            let path = entry.expect("an entry").path();
            if path.is_dir() {
                pending.push(path.clone());
            }
            found.push(
                path.strip_prefix(folder)
                    .expect("under the folder")
                    .display()
                    .to_string(),
            );
        }
    }
    found.sort();
    found
}
