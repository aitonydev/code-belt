//! A write that fails part way. The paths before the failed write are changed, the rest are not, the
//! check does not run, and the text and the JSON name the same files.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use serde_json::Value;

use super::typescript::{TS_FILES, typescript_rename};
use super::{assert_incomplete, call};
use crate::asking::list;

/// Makes a folder unwritable for one test. The permission comes back when the test ends, so the
/// folder can be removed.
struct ReadOnly(PathBuf);

impl ReadOnly {
    fn lock(folder: PathBuf) -> Self {
        std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o555)).expect("a read-only folder");
        Self(folder)
    }
}

impl Drop for ReadOnly {
    fn drop(&mut self) {
        let _ = std::fs::set_permissions(&self.0, std::fs::Permissions::from_mode(0o755));
    }
}

/// The names in a list of files of the JSON answer, in order.
fn names(files: &Value) -> Vec<String> {
    list(files)
        .iter()
        .map(|file| file.as_str().expect("a file name").to_owned())
        .collect()
}

/// The source folder cannot take the staging file of its own writes, so only `loose.ts` is written.
fn lock_src(root: &Path) -> ReadOnly {
    ReadOnly::lock(root.join("src"))
}

#[test]
fn a_write_that_fails_part_way_keeps_the_written_files_and_names_the_rest() {
    let root = crate::keys::workspace(&TS_FILES, true);
    let state = tempfile::tempdir().expect("a state folder");
    let _locked = lock_src(root.path());
    let (code, answer) = typescript_rename(root.path(), state.path(), "assist");
    assert_incomplete(code, &answer);
    assert_eq!(names(&answer["value"]["done"]["applied"]), ["loose.ts"]);
    assert_eq!(
        names(&answer["value"]["done"]["unresolved"]),
        ["src/api.ts", "src/main.ts"]
    );
    assert_eq!(
        answer["value"]["done"]["verification"]["kind"], "not_run",
        "{answer}"
    );
    let loose = std::fs::read_to_string(root.path().join("loose.ts")).expect("loose");
    assert!(loose.contains("assist"), "the written file keeps its edit");
    let api = std::fs::read_to_string(root.path().join("src/api.ts")).expect("api");
    assert!(
        api.contains("source") && !api.contains("assist"),
        "the unwritten file is unchanged"
    );
}

#[test]
fn the_text_and_the_json_name_the_same_changed_and_unchanged_files() {
    let json_root = crate::keys::workspace(&TS_FILES, true);
    let text_root = crate::keys::workspace(&TS_FILES, true);
    let state = tempfile::tempdir().expect("a state folder");
    let _json_locked = lock_src(json_root.path());
    let _text_locked = lock_src(text_root.path());
    let (_, answer) = typescript_rename(json_root.path(), state.path(), "assist");
    let written = names(&answer["value"]["done"]["applied"]);
    let unwritten = names(&answer["value"]["done"]["unresolved"]);
    let output = call(
        text_root.path(),
        state.path(),
        &["change", "rename", "src/api.ts#source", "assist", "--apply"],
        None,
        &[],
    );
    let text = String::from_utf8(output.stdout).expect("the text output");
    assert_eq!(output.status.code(), Some(2), "{text}");
    assert!(text.starts_with("incomplete:"), "{text}");
    let lines: Vec<&str> = text.lines().collect();
    assert!(
        lines.contains(&format!("changed files: {}", written.join(", ")).as_str()),
        "the text lists the changed files of the JSON: {text}"
    );
    assert!(
        lines.contains(&format!("not changed: {}", unwritten.join(", ")).as_str()),
        "the text lists the unchanged files of the JSON: {text}"
    );
    assert_eq!(written, ["loose.ts"]);
}
