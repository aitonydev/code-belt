//! An editor saves a file while the type check of a change runs. A change never restores a file on
//! its own. The save survives, and a passing check of changed bytes cannot verify the plan.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use serde_json::Value;
use tempfile::TempDir;

use super::{assert_check_output, assert_failed_check, call, receipts};
use crate::asking::path_with_tsrs;
use crate::keys::make_fixture;

const RENAME_APPLY: [&str; 6] = [
    "change",
    "rename",
    "src/lib.rs#helper",
    "assist",
    "--apply",
    "--json",
];

/// Writes a stand-in cargo into `bin`. For the type check of `change` (the exact arguments
/// `check --offline --quiet --all-targets --message-format=json`) after the rename, which is when `lib` holds `fn assist`,
/// it first appends the editor's line to `lib`; the check before the change is left alone. With
/// `failure` it then fails with that message. Every other command goes to the real cargo that built
/// this test.
fn stand_in_cargo(bin: &Path, lib: &Path, failure: Option<&str>) {
    let verdict = failure.map_or(String::new(), |message| {
        format!("echo '{message}' >&2; exit 1")
    });
    let script = bin.join("cargo");
    std::fs::write(
        &script,
        format!(
            "#!/bin/sh\nif [ \"$*\" = \"check --offline --quiet --all-targets --message-format=json\" ] && grep -q 'fn assist' '{0}'; then\n  printf '// saved during the check\\n' >> '{0}'\n  {verdict}\nfi\nexec '{1}' \"$@\"\n",
            lib.display(),
            env!("CARGO"),
        ),
    )
    .expect("the stand-in cargo");
    std::fs::set_permissions(&script, std::os::unix::fs::PermissionsExt::from_mode(0o755)).expect("an executable stand-in");
}

/// `PATH` with the folder of the stand-in in front of the folders that the test uses.
fn search_path(bin: &Path) -> PathBuf {
    let mut path = OsString::from(bin);
    path.push(":");
    path.push(path_with_tsrs());
    PathBuf::from(path)
}

/// One rename applied with `--apply` while a stand-in cargo runs its type check. The fields keep
/// the folders alive until the test ends.
struct StandInRun {
    _root: TempDir,
    state: TempDir,
    lib: PathBuf,
    code: Option<i32>,
    answer: Value,
}

/// Applies the rename of `helper` to `assist`, with a stand-in cargo that fails with `failure` if
/// it is given.
fn run_with_stand_in(failure: Option<&str>) -> StandInRun {
    let root = make_fixture("rust");
    let state = tempfile::tempdir().expect("a state folder");
    let bin = tempfile::tempdir().expect("a folder for a stand-in cargo");
    let lib = root.path().join("src/lib.rs");
    stand_in_cargo(bin.path(), &lib, failure);
    let output = call(
        root.path(),
        state.path(),
        &RENAME_APPLY,
        None,
        &[("PATH", search_path(bin.path()))],
    );
    let answer: Value = serde_json::from_slice(&output.stdout).expect("one line of JSON");
    StandInRun { _root: root, state, lib, code: output.status.code(), answer }
}

/// The editor's line is still in the file, and so are the edits of the rename.
fn assert_save_and_edits_stay(lib: &Path) {
    let source = std::fs::read_to_string(lib).expect("the edited file");
    assert!(
        source.contains("// saved during the check"),
        "the editor's save was overwritten"
    );
    assert!(
        source.contains("fn assist(side: u32)") && !source.contains("helper"),
        "the edits of the rename are gone"
    );
}

#[test]
fn an_editor_save_during_a_passing_check_survives_the_change() {
    let run = run_with_stand_in(None);
    assert_eq!(run.code, Some(2), "{}", run.answer);
    assert_eq!(
        run.answer["value"]["done"]["verification"]["kind"], "stale",
        "{}",
        run.answer
    );
    assert_eq!(
        run.answer["coverage"]["gaps"],
        serde_json::json!([{"kind":"verification_stale","file":"src/lib.rs"}])
    );
    assert_eq!(
        run.answer["value"]["done"]["applied"],
        serde_json::json!(["src/lib.rs"])
    );
    assert_eq!(
        run.answer["value"]["done"]["unresolved"],
        serde_json::json!([])
    );
    assert_save_and_edits_stay(&run.lib);
}

#[test]
fn an_editor_save_during_a_failing_check_survives_and_the_edits_stay() {
    let run = run_with_stand_in(Some("error: planted failure"));
    assert_failed_check(run.code, &run.answer);
    assert_check_output(&run.answer, "planted failure");
    assert_save_and_edits_stay(&run.lib);
    let receipt = run.answer["value"]["done"]["recovery"]["receipt"]
        .as_str()
        .expect("a receipt");
    assert!(
        receipts(run.state.path())
            .join(receipt)
            .join("manifest.json")
            .is_file()
    );
}
