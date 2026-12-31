//! The helpers of the `change` tests: one call of the executable, the plan of a rename, the bytes of
//! the fixture, the receipts of a state folder, and the checks that every failed change shares.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Output, Stdio};

use serde_json::{Value, json};

use crate::asking::{list, path_with_tsrs, text};

/// Writes `.venv/bin/isort` in `root`: a stand-in for a project's isort that puts the import lines
/// of its input in byte order and keeps the other lines after them.
pub(super) fn stand_in_isort(root: &Path) {
    let script = "#!/bin/sh\ncase \"$*\" in *--version-number*) echo 0.0.0; exit 0;; esac\ninput=$(cat)\nprintf '%s\\n' \"$input\" | grep -E '^(from|import) ' | LC_ALL=C sort\nprintf '%s\\n' \"$input\" | grep -vE '^(from|import) '\n";
    stand_in(root, "isort", script);
}

/// Writes `.venv/bin/black` in `root`: a stand-in for a project's Black that gives the argument of
/// a `print` of more than 15 characters a line of its own, in each file it is given.
pub(super) fn stand_in_black(root: &Path) {
    let script = "#!/bin/sh\nfor file; do case \"$file\" in *.py)\nawk '/^print\\(.{16,}\\)$/ { print \"print(\"; print \"    \" substr($0, 7, length($0) - 7); print \")\"; next } { print }' \"$file\" > \"$file.new\" && mv \"$file.new\" \"$file\";;\nesac; done\n";
    stand_in(root, "black", script);
}

/// Writes `.venv/bin/ruff` in `root`: a stand-in for a project's `ruff format` that reads standard
/// input and lays out a long `print` as the stand-in for Black does, with a comma after the argument.
pub(super) fn stand_in_ruff(root: &Path) {
    let script = "#!/bin/sh\n[ \"$1\" = format ] || exit 2\nawk '/^print\\(.{16,}\\)$/ { print \"print(\"; print \"    \" substr($0, 7, length($0) - 7) \",\"; print \")\"; next } { print }'\n";
    stand_in(root, "ruff", script);
}

fn stand_in(root: &Path, program: &str, script: &str) {
    let folder = root.join(".venv/bin");
    std::fs::create_dir_all(&folder).expect("the environment folder");
    std::fs::write(folder.join(program), script).expect("the stand-in");
    let runs = std::os::unix::fs::PermissionsExt::from_mode(0o755);
    std::fs::set_permissions(folder.join(program), runs).expect("a program");
}

/// One call of the executable with its own state folder and, when given, a request on standard
/// input. `extra` adds environment variables to the call. The cache and the Cargo home of the call
/// are folders of the state folder, so neither the build folder of a check nor Cargo's own records
/// leave the test's temporary space. The search path starts with the toolchain that built the test,
/// so Cargo runs without the version manager, which refuses a Cargo home it did not install.
pub(super) fn call(
    root: &Path,
    state: &Path,
    arguments: &[&str],
    request: Option<&Value>,
    extra: &[(&str, PathBuf)],
) -> Output {
    let text = request.map(|request| format!("{request}\n"));
    call_with_input(
        root,
        state,
        arguments,
        text.as_deref().map(str::as_bytes),
        extra,
    )
}

/// One call of the executable whose standard input is the bytes given, as they are.
pub(super) fn call_with_input(
    root: &Path,
    state: &Path,
    arguments: &[&str],
    input: Option<&[u8]>,
    extra: &[(&str, PathBuf)],
) -> Output {
    let mut command = crate::asking::command();
    command
        .args(arguments)
        .arg("--workspace")
        .arg(root)
        .env("PATH", path_with_tsrs())
        .env("XDG_STATE_HOME", state)
        .env("XDG_CACHE_HOME", state.join("cache"))
        .env("CARGO_HOME", state.join("cargo"))
        .env("RUSTC_WRAPPER", "")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        });
    for (name, value) in extra {
        command.env(name, value);
    }
    let mut child = command.spawn().expect("run code");
    if let Some(bytes) = input {
        let mut stdin = child.stdin.take().expect("the input is open");
        stdin.write_all(bytes).expect("write the input");
    }
    child.wait_with_output().expect("code ends")
}

pub(super) fn rename(root: &Path, state: &Path, more: &[&str]) -> (Option<i32>, Value) {
    let mut arguments = vec!["change", "rename", "src/lib.rs#helper"];
    arguments.extend(more);
    arguments.push("--json");
    let output = call(root, state, &arguments, None, &[]);
    let answer = serde_json::from_slice(&output.stdout).expect("one line of JSON");
    (output.status.code(), answer)
}

/// `file:line:column-end=new` of each edit of a list of edits.
pub(super) fn edits(plan: &Value) -> Vec<String> {
    list(plan)
        .iter()
        .map(|edit| {
            let span = &edit["span"];
            format!(
                "{}:{}:{}-{}={}",
                text(&span["file"]),
                span["start"]["line"],
                span["start"]["column"],
                span["end"]["column"],
                text(&edit["newText"])
            )
        })
        .collect()
}

/// The bytes of every file of the fixture.
pub(super) fn digests(root: &Path) -> BTreeMap<String, Vec<u8>> {
    ["src/lib.rs", "src/shapes.rs", "Cargo.toml"]
        .iter()
        .map(|file| {
            let bytes = std::fs::read(root.join(file)).expect("a file of the fixture");
            ((*file).to_owned(), bytes)
        })
        .collect()
}

/// The receipts folder of one state folder.
pub(super) fn receipts(state: &Path) -> PathBuf {
    state.join("code-belt/receipts")
}

/// The manifest of one receipt, read back from the state folder.
pub(super) fn manifest(state: &Path, receipt: &str) -> Value {
    let path = receipts(state).join(receipt).join("manifest.json");
    serde_json::from_slice(&std::fs::read(&path).expect("the receipt manifest")).expect("JSON")
}

/// Runs `change apply` with a request on standard input, in the state folder of the test.
pub(super) fn apply_request(root: &Path, state: &Path, request: &Value) -> (Option<i32>, Value) {
    let output = call(
        root,
        state,
        &["change", "apply", "--request", "-", "--json"],
        Some(request),
        &[],
    );
    let answer = serde_json::from_slice(&output.stdout).expect("one line of JSON");
    (output.status.code(), answer)
}

/// A change that stopped with some of its edits kept: exit 2, and the outcome is incomplete.
pub(super) fn assert_incomplete(code: Option<i32>, answer: &Value) {
    assert_eq!(code, Some(2), "{answer}");
    assert_eq!(answer["kind"], "incomplete", "{answer}");
}

/// A change whose check failed: incomplete, with the failed check and its edits kept.
pub(super) fn assert_failed_check(code: Option<i32>, answer: &Value) {
    assert_incomplete(code, answer);
    assert_eq!(
        answer["value"]["done"]["verification"]["kind"], "failed",
        "{answer}"
    );
}

/// The output of the failed check in an answer names `needle`.
pub(super) fn assert_check_output(answer: &Value, needle: &str) {
    assert!(
        text(&answer["value"]["done"]["verification"]["output"]).contains(needle),
        "{answer}"
    );
}

/// That the change applied, exited 0 and passed a check whose command line `by` accepts.
pub(super) fn assert_applied_and_verified(code: Option<i32>, answer: &Value, by: impl Fn(&str) -> bool) {
    assert_eq!(
        (code, &answer["value"]["effected"]),
        (Some(0), &json!("applied")),
        "{answer}"
    );
    let verification = &answer["value"]["done"]["verification"];
    assert_eq!(verification["kind"], json!("passed"), "{answer}");
    assert!(verification["by"].as_str().is_some_and(by), "{answer}");
}
