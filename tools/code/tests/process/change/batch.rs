//! `change batch` through the executable: several edits of several files in one call, each way an
//! edit is refused with nothing written, a failed check that keeps the edits until `change recover`,
//! the block form carrying text that holds its own marks, and a stored plan applied by
//! `change apply`.

use std::path::Path;

use serde_json::{Value, json};
use tempfile::TempDir;

use super::{call, call_with_input, digests, receipts};
use crate::asking::{list, text};
use crate::keys::make_fixture;

/// One `change batch` with the block form on standard input: planned, or applied when `apply`.
fn batch(root: &Path, state: &Path, input: &str, apply: bool) -> (Option<i32>, Value) {
    let mut arguments = vec!["change", "batch", "--json"];
    if apply {
        arguments.push("--apply");
    }
    let output = call_with_input(root, state, &arguments, Some(input.as_bytes()), &[]);
    let answer = serde_json::from_slice(&output.stdout).expect("one line of JSON");
    (output.status.code(), answer)
}

fn read(root: &Path, file: &str) -> String {
    std::fs::read_to_string(root.join(file)).expect("a file of the workspace")
}

fn write(root: &Path, file: &str, contents: &str) {
    let path = root.join(file);
    std::fs::create_dir_all(path.parent().expect("a folder")).expect("make the folder");
    std::fs::write(path, contents).expect("write a file");
}

/// A workspace that holds these files and nothing else, and a state folder.
fn folder(files: &[(&str, &str)]) -> (TempDir, TempDir) {
    let root = tempfile::tempdir().expect("a workspace");
    for (file, contents) in files {
        write(root.path(), file, contents);
    }
    (root, tempfile::tempdir().expect("a state folder"))
}

#[test]
fn checking_a_batch_uses_the_same_number_of_compiler_starts_for_any_number_of_loose_roots() {
    use std::os::unix::fs::PermissionsExt;

    let starts = [1, 12].map(|count| {
        let (root, state) = folder(&[
            (
                "tsconfig.json",
                r#"{"files":["src/value.ts"],"compilerOptions":{"target":"esnext"}}"#,
            ),
            ("src/value.ts", "export const answer = 1;\n"),
            ("bridge.ts", "export { answer } from './src/value';\n"),
            ("caller.ts", "import { answer } from './bridge';\n"),
        ]);
        for n in 0..count {
            write(
                root.path(),
                &format!("loose{n}.ts"),
                "export const untouched = 0;\n",
            );
        }
        let shim = state.path().join("tsrs");
        std::fs::write(
            &shim,
            "#!/bin/sh\necho call >> \"$XDG_STATE_HOME/runs\"\nPATH=$ORIGINAL_PATH exec tsrs \"$@\"\n",
        )
        .expect("counter");
        std::fs::set_permissions(&shim, std::fs::Permissions::from_mode(0o755)).expect("executable");
        let input = b"<<<<<<< swap src/value.ts\nexport const answer = 1;\n=======\nexport const answer = 2;\n>>>>>>>\nend 1\n";
        let result = call_with_input(
            root.path(),
            state.path(),
            &["change", "batch", "--apply", "--json"],
            Some(input),
            &[
                ("PATH", state.path().to_owned()),
                ("ORIGINAL_PATH", crate::asking::path_with_tsrs().into()),
            ],
        );
        let answer: Value = serde_json::from_slice(&result.stdout).expect("batch answer");
        assert_eq!(
            answer["value"]["done"]["change"]["verification"]["kind"], "passed",
            "{answer}"
        );
        let gaps = list(&answer["coverage"]["gaps"]);
        let files: Vec<_> = gaps.iter().map(|gap| text(&gap["file"])).collect();
        assert_eq!(files, ["bridge.ts", "caller.ts"], "{answer}");
        read(state.path(), "runs").lines().count()
    });
    assert!(starts[0] > 0);
    assert_eq!(starts[0], starts[1]);
}

/// `file change +added -removed` of each file of an answer.
fn files(files: &Value) -> Vec<String> {
    list(files)
        .iter()
        .map(|file| {
            format!(
                "{} {} +{} -{}",
                text(&file["file"]),
                text(&file["change"]),
                file["added"],
                file["removed"]
            )
        })
        .collect()
}

/// `edit:kind` of each edit that a refusal names.
fn faults(code: Option<i32>, answer: &Value) -> Vec<String> {
    assert_eq!(code, Some(3), "{answer}");
    assert_eq!(
        answer["refusal"]["why"]["kind"], "batch_refused",
        "{answer}"
    );
    list(&answer["refusal"]["why"]["edits"])
        .iter()
        .map(|edit| format!("{}:{}", edit["edit"], text(&edit["fault"]["kind"])))
        .collect()
}

fn applied(code: Option<i32>, answer: &Value) -> &Value {
    assert_eq!(
        (code, &answer["value"]["effected"]),
        (Some(0), &json!("applied")),
        "{answer}"
    );
    &answer["value"]["done"]
}

/// `change recover` of the receipt that an applied batch gave.
fn recover(root: &Path, state: &Path, done: &Value) {
    let receipt = text(&done["change"]["recovery"]["receipt"]);
    let recovered = call(root, state, &["change", "recover", receipt], None, &[]);
    assert_eq!(recovered.status.code(), Some(0));
}

const THREE_EDITS: &str = "<<<<<<< swap src/lib.rs
    side + 1
=======
    side + 2
>>>>>>>
<<<<<<< after src/lib.rs#never_used

/// Added by the batch.
fn added() -> u32 {
    3
}
>>>>>>>
<<<<<<< replace src/shapes.rs#Square.diagonal
/// The diagonal, more or less.
pub fn diagonal(&self) -> u32 {
    self.side * 7 / 5
}
>>>>>>>
end 3
";

#[test]
fn three_edits_of_two_files_are_planned_then_applied_verified_and_recovered() {
    let root = make_fixture("rust");
    let state = tempfile::tempdir().expect("a state folder");
    let before = digests(root.path());

    let (code, planned) = batch(root.path(), state.path(), THREE_EDITS, false);
    assert_eq!(
        (code, &planned["value"]["effected"]),
        (Some(0), &json!("planned")),
        "{planned}"
    );
    assert_eq!(
        files(&planned["value"]["plan"]["files"]),
        ["src/lib.rs edited +6 -1", "src/shapes.rs edited +2 -2"]
    );
    assert_eq!(digests(root.path()), before, "a plan writes nothing");
    assert!(!receipts(state.path()).exists());

    let (code, answer) = batch(root.path(), state.path(), THREE_EDITS, true);
    let done = applied(code, &answer);
    assert_eq!(done["change"]["verification"]["kind"], "passed", "{answer}");
    assert!(
        text(&done["change"]["verification"]["by"]).starts_with("cargo check"),
        "{answer}"
    );
    let lib = read(root.path(), "src/lib.rs");
    assert!(lib.contains("    side + 2\n}"), "{lib}");
    assert!(
        lib.contains("    \"never_used\"\n}\n\n/// Added by the batch.\nfn added() -> u32 {\n    3\n}\n\n#[cfg(test)]"),
        "{lib}"
    );
    let shapes = read(root.path(), "src/shapes.rs");
    assert!(
        shapes.contains(
            "    /// The diagonal, more or less.\n    pub fn diagonal(&self) -> u32 {\n        self.side * 7 / 5\n    }\n}"
        ),
        "{shapes}"
    );

    recover(root.path(), state.path(), done);
    assert_eq!(digests(root.path()), before);
}

/// Each edit but the last is wrong in another way; the last would be fine alone.
const BAD_EDITS: &str = "<<<<<<< swap src/lib.rs
nowhere
=======
x
>>>>>>>
<<<<<<< swap src/lib.rs
helper(
=======
assist(
>>>>>>>
<<<<<<< replace src/twice.rs#f
pub fn f() {}
>>>>>>>
<<<<<<< swap src/shapes.rs
    pub fn new(side: u32) -> Self {
=======
    pub fn new(side: u32) -> Self
>>>>>>>
<<<<<<< swap src/lib.rs
    side + 1
=======
    side + 3
>>>>>>>
<<<<<<< replace src/lib.rs#helper
fn helper(side: u32) -> u32 {
    side
}
>>>>>>>
<<<<<<< swap src/lib.rs
fn only_in_tests
=======
fn still_in_tests
>>>>>>>
<<<<<<< create Cargo.toml
x
>>>>>>>
<<<<<<< swap outside.txt
x
=======
y
>>>>>>>
<<<<<<< swap .git/config
[core]
=======
[x]
>>>>>>>
end 10
";

#[test]
fn every_edit_that_cannot_be_made_is_named_and_nothing_is_written() {
    let root = make_fixture("rust");
    let state = tempfile::tempdir().expect("a state folder");
    write(
        root.path(),
        "src/twice.rs",
        "mod a {\n    pub fn f() {}\n}\nmod b {\n    pub fn f() {}\n}\n",
    );
    let outside = tempfile::NamedTempFile::new().expect("a file outside");
    std::fs::write(outside.path(), "x\n").expect("write it");
    std::os::unix::fs::symlink(outside.path(), root.path().join("outside.txt")).expect("a link");
    let before = digests(root.path());

    let (code, answer) = batch(root.path(), state.path(), BAD_EDITS, true);

    assert_eq!(
        faults(code, &answer),
        [
            "1:not_found",
            "2:found",
            "3:ambiguous",
            "4:not_parsed",
            "6:overlaps",
            "8:refused",
            "9:refused",
            "10:refused"
        ]
    );
    let edits = list(&answer["refusal"]["why"]["edits"]);
    assert_eq!(edits[1]["fault"]["lines"], json!([8, 12]), "{answer}");
    assert_eq!(
        list(&edits[2]["fault"]["declarations"]).len(),
        2,
        "{answer}"
    );
    assert_eq!(edits[4]["fault"]["with"], 5, "{answer}");
    assert_eq!(digests(root.path()), before, "nothing is written");
    assert_eq!(
        std::fs::read_to_string(outside.path()).expect("read"),
        "x\n"
    );
    assert!(!receipts(state.path()).exists());
}

#[test]
fn a_batch_whose_check_fails_keeps_its_edits_until_recover() {
    let root = make_fixture("rust");
    let state = tempfile::tempdir().expect("a state folder");
    let before = digests(root.path());
    let input = "<<<<<<< swap src/lib.rs\n    helper(side) +\n=======\n    missing(side) +\n>>>>>>>\n\
        <<<<<<< swap src/shapes.rs\nside * side\n=======\nside + side\n>>>>>>>\nend 2\n";

    let (code, answer) = batch(root.path(), state.path(), input, true);

    assert_eq!(code, Some(2), "{answer}");
    let done = &answer["value"]["done"];
    assert_eq!(done["change"]["verification"]["kind"], "failed", "{answer}");
    assert!(
        text(&done["change"]["verification"]["output"]).contains("missing"),
        "{answer}"
    );
    assert!(read(root.path(), "src/lib.rs").contains("missing(side)"));
    assert!(read(root.path(), "src/shapes.rs").contains("side + side"));
    recover(root.path(), state.path(), done);
    assert_eq!(digests(root.path()), before);
}

/// A file that holds the fences of the block form, and merge conflict marks.
const MARKED: &str = "# Title\n=======\n<<<<<<< swap README.md\nold\n>>>>>>>\nend 1\n";

#[test]
fn text_that_holds_the_marks_goes_in_with_a_longer_fence_and_is_refused_without_one() {
    let (root, state) = folder(&[("README.md", "intro\n")]);

    let short = format!("<<<<<<< create docs/form.md\n{MARKED}>>>>>>>\nend 1\n");
    let (code, answer) = batch(root.path(), state.path(), &short, true);
    assert_eq!(code, Some(3), "{answer}");
    assert_eq!(
        answer["refusal"]["why"]["kind"], "batch_not_read",
        "{answer}"
    );
    assert!(!root.path().join("docs/form.md").exists());

    let long = format!(
        "<<<<<<<<<< create docs/form.md\n{MARKED}>>>>>>>>>>\n<<<<<<<<<< swap README.md\nintro\n==========\n{MARKED}>>>>>>>>>>\nend 2\n"
    );
    let (code, answer) = batch(root.path(), state.path(), &long, true);
    let done = applied(code, &answer);
    assert_eq!(
        done["change"]["verification"]["by"], "file presence and mode readback",
        "{answer}"
    );
    assert_eq!(read(root.path(), "docs/form.md"), MARKED);
    assert_eq!(
        read(root.path(), "README.md"),
        format!("{}\n", MARKED.trim_end_matches('\n'))
    );
}

#[test]
fn a_stored_plan_applies_and_a_file_that_no_compiler_reads_is_said_so() {
    let (root, state) = folder(&[
        ("app.yaml", "name: a\nport: 1\n"),
        ("notes.txt", "a\nb\nc\n"),
    ]);
    let input = "<<<<<<< swap app.yaml\nport: 1\n=======\nport: 2\n>>>>>>>\n\
        <<<<<<< swap notes.txt\nb\n=======\n>>>>>>>\nend 2\n";
    let (code, planned) = batch(root.path(), state.path(), input, false);
    assert_eq!(code, Some(0), "{planned}");
    assert_eq!(
        files(&planned["value"]["plan"]["files"]),
        ["app.yaml edited +1 -1", "notes.txt edited +0 -1"]
    );
    assert_eq!(planned["value"]["plan"]["files"][0]["compiled"], false);

    let request = json!({"plan": planned["value"]["plan"]["change"]});
    let (code, answer) = super::apply_request(root.path(), state.path(), &request);

    assert_eq!(code, Some(0), "{answer}");
    assert_eq!(read(root.path(), "app.yaml"), "name: a\nport: 2\n");
    assert_eq!(read(root.path(), "notes.txt"), "a\nc\n");
}

#[test]
fn a_batch_of_rust_and_typescript_runs_the_check_of_each() {
    let root = make_fixture("rust");
    let state = tempfile::tempdir().expect("a state folder");
    write(
        root.path(),
        "web/twice.ts",
        "export const twice = (n: number): number => n * 2;\n",
    );
    let input = "<<<<<<< swap src/lib.rs\n    side + 1\n=======\n    side + 4\n>>>>>>>\n\
        <<<<<<< after web/twice.ts#twice\nexport const four: string = twice(2);\n>>>>>>>\nend 2\n";

    let (code, answer) = batch(root.path(), state.path(), input, true);

    assert_eq!(code, Some(2), "{answer}");
    let verification = &answer["value"]["done"]["change"]["verification"];
    assert_eq!(verification["kind"], "failed", "{answer}");
    let by = text(&verification["by"]);
    assert!(by.contains("twice.ts") && !by.contains("cargo"), "{answer}");
    assert!(
        text(&verification["output"]).contains("web/twice.ts"),
        "{answer}"
    );
}

#[test]
fn a_delete_is_made_only_where_can_delete_allows_it() {
    let (root, state) = folder(&[
        ("src/used.ts", "export const used = 1;\n"),
        (
            "src/main.ts",
            "import { used } from './used';\nexport const main = used;\n",
        ),
        ("src/orphan.ts", "export const orphan = 1;\n"),
    ]);
    let input = "<<<<<<< delete src/used.ts\n>>>>>>>\n<<<<<<< delete src/orphan.ts\n>>>>>>>\nend 2\n";
    let (code, answer) = batch(root.path(), state.path(), input, true);
    assert_eq!(faults(code, &answer), ["1:refused"]);
    assert!(root.path().join("src/orphan.ts").exists());

    let input = "<<<<<<< delete src/orphan.ts\n>>>>>>>\nend 1\n";
    let (code, answer) = batch(root.path(), state.path(), input, true);
    let done = applied(code, &answer);
    assert_eq!(files(&done["files"]), ["src/orphan.ts deleted +0 -1"]);
    assert!(!root.path().join("src/orphan.ts").exists());
}

/// `change batch` with more options than `--json`, and variables beside the usual ones.
fn batch_with(
    root: &Path,
    state: &Path,
    input: &str,
    options: &[&str],
    extra: &[(&str, std::path::PathBuf)],
) -> (Option<i32>, Value) {
    let arguments = [["change", "batch", "--json"].as_slice(), options].concat();
    let output = call_with_input(root, state, &arguments, Some(input.as_bytes()), extra);
    let answer = serde_json::from_slice(&output.stdout).expect("one line of JSON");
    (output.status.code(), answer)
}

/// `edit:kind` of each edit that a partial batch left out.
fn left_out(answer: &Value) -> Vec<String> {
    list(&answer["coverage"]["gaps"])
        .iter()
        .filter(|gap| gap["kind"] == "left_out")
        .map(|gap| format!("{}:{}", gap["edit"], text(&gap["fault"]["kind"])))
        .collect()
}

/// One edit that fits, one that is not there, two that overlap and one that breaks its file.
const MIXED: &str = "<<<<<<< swap a.txt
one
=======
1
>>>>>>>
<<<<<<< swap a.txt
two
three
missing
=======
x
>>>>>>>
<<<<<<< swap b.txt
alpha beta
=======
x
>>>>>>>
<<<<<<< swap b.txt
beta gamma
=======
y
>>>>>>>
<<<<<<< swap c.json
{
=======
[
>>>>>>>
end 5
";

#[test]
fn a_partial_batch_makes_the_edits_that_fit_and_names_each_other_one() {
    let files = [
        ("a.txt", "one\ntwo\nthree\nfour\n"),
        ("b.txt", "alpha beta gamma\n"),
        ("c.json", "{}\n"),
    ];
    let (root, state) = folder(&files);

    let (code, answer) = batch_with(root.path(), state.path(), MIXED, &["--apply"], &[]);
    assert_eq!(
        faults(code, &answer),
        ["2:not_found", "4:overlaps", "5:not_parsed"]
    );
    assert_eq!(
        answer["refusal"]["why"]["edits"][0]["fault"]["differs"]["line"], 4,
        "{answer}"
    );
    assert_eq!(read(root.path(), "a.txt"), files[0].1);

    let (code, answer) = batch_with(
        root.path(),
        state.path(),
        MIXED,
        &["--apply", "--partial"],
        &[],
    );
    assert_eq!(code, Some(2), "{answer}");
    assert_eq!(
        left_out(&answer),
        ["2:not_found", "3:overlaps", "4:overlaps", "5:not_parsed"]
    );
    assert_eq!(files_of(&answer), ["a.txt edited +1 -1"]);
    assert_eq!(read(root.path(), "a.txt"), "1\ntwo\nthree\nfour\n");
    assert_eq!(read(root.path(), "b.txt"), files[1].1);
    assert_eq!(read(root.path(), "c.json"), files[2].1);

    let (code, answer) = batch_with(
        root.path(),
        state.path(),
        MIXED,
        &["--apply", "--partial"],
        &[],
    );
    assert_eq!(code, Some(3), "no edit fits any more: {answer}");
    assert_eq!(
        answer["refusal"]["why"]["kind"], "batch_refused",
        "{answer}"
    );
}

fn files_of(answer: &Value) -> Vec<String> {
    files(&answer["value"]["done"]["files"])
}

#[test]
fn a_batch_whose_checker_is_not_installed_is_written_and_never_called_verified() {
    let root = make_fixture("rust");
    write(root.path(), "tool.py", "VALUE = 1\n");
    let state = tempfile::tempdir().expect("a state folder");
    let empty = tempfile::tempdir().expect("a folder with no program");
    let bare = [
        ("PATH", empty.path().to_path_buf()),
        (
            "CODE_BELT_BASEDPYRIGHT_DIR",
            empty.path().join("not installed"),
        ),
    ];
    let input = "<<<<<<< swap src/lib.rs\n    side + 1\n=======\n    side + 2\n>>>>>>>\n\
        <<<<<<< swap tool.py\nVALUE = 1\n=======\nVALUE = 2\n>>>>>>>\nend 2\n";

    let (code, answer) = batch_with(root.path(), state.path(), input, &["--apply"], &bare);

    assert_eq!(code, Some(2), "{answer}");
    let check = &answer["value"]["done"]["change"]["verification"];
    assert_eq!(check["kind"], "not_run", "{answer}");
    let reason = text(&check["reason"]);
    for said in [
        "src/lib.rs was not checked",
        "tool.py was not checked",
        "https://rustup.rs",
        "basedpyright",
    ] {
        assert!(reason.contains(said), "{said}: {reason}");
    }
    assert!(read(root.path(), "src/lib.rs").contains("side + 2"));
    assert_eq!(read(root.path(), "tool.py"), "VALUE = 2\n");

    // A change that Code Belt works out itself refuses as before.
    let output = call_with_input(
        root.path(),
        state.path(),
        &[
            "change",
            "replace",
            "tool.py#VALUE",
            "--with",
            "-",
            "--apply",
            "--json",
        ],
        Some(b"VALUE = 3\n"),
        &bare,
    );
    assert_eq!(
        output.status.code(),
        Some(3),
        "{}",
        String::from_utf8_lossy(&output.stdout)
    );
    assert_eq!(read(root.path(), "tool.py"), "VALUE = 2\n");
}

#[test]
fn the_text_of_an_unverified_change_says_why_once() {
    let root = tempfile::tempdir().expect("a workspace");
    write(root.path(), "tool.py", "VALUE = 1\n");
    let state = tempfile::tempdir().expect("a state folder");
    let absent = [(
        "CODE_BELT_BASEDPYRIGHT_DIR",
        root.path().join("not installed"),
    )];
    let input = "<<<<<<< swap tool.py\nVALUE = 1\n=======\nVALUE = 2\n>>>>>>>\nend 1\n";

    let output = call_with_input(
        root.path(),
        state.path(),
        &["change", "batch", "--apply"],
        Some(input.as_bytes()),
        &absent,
    );

    let said = String::from_utf8_lossy(&output.stdout);
    assert_eq!(output.status.code(), Some(2), "{said}");
    assert_eq!(said.matches("tool.py was not checked").count(), 1, "{said}");
}

#[test]
fn a_check_leaves_each_lock_file_as_the_change_left_it() {
    let input = "<<<<<<< swap src/lib.rs\n    side + 1\n=======\n    side + 2\n>>>>>>>\nend 1\n";
    // A lock that lags its manifest, which Cargo rewrites as it checks, and no lock at all, which
    // Cargo creates.
    for locked in [true, false] {
        let root = make_fixture("rust");
        let manifest = read(root.path(), "Cargo.toml").replace("version = \"0.0.0\"", "version = \"0.0.1\"");
        write(root.path(), "Cargo.toml", &manifest);
        if !locked {
            std::fs::remove_file(root.path().join("Cargo.lock")).expect("remove the lock");
        }
        let state = tempfile::tempdir().expect("a state folder");
        let lock = || std::fs::read(root.path().join("Cargo.lock")).ok();
        let before = (digests(root.path()), lock());

        let (code, answer) = batch(root.path(), state.path(), input, true);

        assert_eq!(code, Some(0), "{answer}");
        assert!(read(root.path(), "src/lib.rs").contains("side + 2"));
        assert_eq!(lock(), before.1, "a lock file is there: {locked}");

        let receipt = text(&answer["value"]["done"]["change"]["recovery"]["receipt"]);
        let output = call(
            root.path(),
            state.path(),
            &["change", "recover", receipt],
            None,
            &[],
        );
        assert_eq!(output.status.code(), Some(0));
        assert_eq!((digests(root.path()), lock()), before);
    }
}
