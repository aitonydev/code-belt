//! Two copies of one workspace share a target folder, as two worktrees of a repository do. The other
//! copy is edited and checked in that folder after a broken rewrite is written and before the check
//! of the change reads its build state. The check of the change must still see the broken code.

use std::path::Path;

use super::{assert_check_output, assert_failed_check, call};
use crate::asking::path_with_tsrs;
use crate::keys::make_fixture;

/// Writes a stand-in cargo into `bin`. For the check of a change it first edits and checks
/// `sibling` in the caller's target folder, without the build folder of the change, and writes the
/// exit status of that check to `status`. Then, and for every other command, it runs the real cargo.
fn stand_in_cargo(bin: &Path, sibling: &Path, status: &Path) {
    let script = bin.join("cargo");
    std::fs::write(
        &script,
        format!(
            "#!/bin/sh\nif [ \"$*\" = \"check --offline --quiet --all-targets --message-format=json\" ]; then\n  printf '// edited in another worktree\\n' >> '{sibling}/src/lib.rs'\n  (cd '{sibling}' && env -u CARGO_BUILD_BUILD_DIR '{cargo}' check --offline --quiet --all-targets)\n  echo $? > '{status}'\nfi\nexec '{cargo}' \"$@\"\n",
            sibling = sibling.display(),
            status = status.display(),
            cargo = env!("CARGO"),
        ),
    )
    .expect("the stand-in cargo");
    std::fs::set_permissions(&script, std::os::unix::fs::PermissionsExt::from_mode(0o755)).expect("an executable stand-in");
}

#[test]
fn a_broken_rewrite_fails_its_check_when_a_sibling_workspace_was_just_checked_in_the_same_target() {
    let root = make_fixture("rust");
    let sibling = make_fixture("rust");
    let state = tempfile::tempdir().expect("a state folder");
    let target = tempfile::tempdir().expect("a target folder that both copies share");
    let bin = tempfile::tempdir().expect("a folder for a stand-in cargo");
    let status = bin.path().join("sibling.status");
    stand_in_cargo(bin.path(), sibling.path(), &status);
    let mut path = std::ffi::OsString::from(bin.path());
    path.push(":");
    path.push(path_with_tsrs());
    let arguments = [
        "change",
        "rewrite",
        "--language",
        "rust",
        "--pattern",
        "helper($ARG)",
        "--replacement",
        "helper_renamed($ARG)",
        "--apply",
        "--json",
    ];
    let output = call(
        root.path(),
        state.path(),
        &arguments,
        None,
        &[
            ("PATH", path.into()),
            ("CARGO_TARGET_DIR", target.path().to_path_buf()),
        ],
    );
    let answer: serde_json::Value = serde_json::from_slice(&output.stdout).expect("one line of JSON");
    assert_eq!(
        std::fs::read_to_string(&status).expect("the sibling was checked"),
        "0\n",
        "the sibling's check passed in the shared target folder"
    );
    assert_failed_check(output.status.code(), &answer);
    assert_check_output(&answer, "helper_renamed");
}
