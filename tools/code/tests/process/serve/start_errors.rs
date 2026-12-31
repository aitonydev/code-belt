//! A permanent keeper-socket error is returned directly; only a missing or stale listener may start the keeper.

use std::io::ErrorKind;
use std::os::unix::net::UnixStream;

use ait_core::{OutcomeKind, exit_code};
use serde_json::Value;

use super::support::two_files;
use crate::asking::path_with_tsrs;

#[test]
fn a_long_keeper_socket_path_returns_the_os_error_without_starting_a_keeper() {
    let workspace = two_files();
    let parent = tempfile::tempdir().expect("a parent for the keeper folder");
    let folder = parent.path().join("k".repeat(180));
    let socket = folder.join("keeper.sock");
    let socket_error = UnixStream::connect(&socket).expect_err("the socket path is overlong");
    assert!(
        !matches!(
            socket_error.kind(),
            ErrorKind::NotFound | ErrorKind::ConnectionRefused
        ),
        "the fixture must cause a permanent socket error: {socket_error:?}"
    );

    let output = crate::asking::command()
        .args([
            "refs",
            "src/greet.ts#greet",
            "--json",
            "--sessions",
            "kept",
            "--workspace",
        ])
        .arg(workspace.path())
        .env("CODE_BELT_KEEPER_DIR", &folder)
        .env("PATH", path_with_tsrs())
        .output()
        .expect("run code against the overlong keeper socket path");
    let outcome: Value = serde_json::from_slice(&output.stdout).expect("the outcome is JSON");
    assert_eq!(outcome["kind"], "refused", "{outcome}");
    assert_eq!(outcome["refusal"]["kind"], "provider_failed", "{outcome}");
    assert_eq!(outcome["refusal"]["stage"], "request", "{outcome}");
    let detail = outcome["refusal"]["detail"]
        .as_str()
        .expect("the provider failure detail");
    assert!(
        detail.contains(&socket_error.to_string()),
        "the refusal keeps the actual socket error: {outcome}; OS error: {socket_error:?}"
    );
    assert_eq!(
        output.status.code(),
        Some(i32::from(exit_code(OutcomeKind::Refused))),
        "{output:?}"
    );
    assert!(!folder.exists(), "the keeper folder was not created");
    assert!(
        !folder.join("keeper.pid").exists(),
        "no keeper pid was written"
    );
    assert!(!socket.exists(), "no keeper socket was bound");
}
