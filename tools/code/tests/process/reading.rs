//! The words and the reading that a caller gets from the built executable: the line that says what
//! a declaration is, and the first line of `can-delete`, which reads the answer of `refs`. Each
//! test runs `code-belt` on a small TypeScript workspace and compares its text with the sentence that
//! the source of the command line gives, so a change of either sentence, or of the operation that
//! `can-delete` reads, fails here.

use std::path::Path;
use std::process::{Command, Output};

use crate::keys::workspace;

const STORE: &str = "export function used(): number {\n  return 1;\n}\n\nexport function unusedThing(): void {}\nfunction localOnly(): void {}\n";
const MAIN: &str = "import { used } from './store';\nconsole.log(used());\n";

fn files() -> Vec<(&'static str, &'static str)> {
    vec![("src/store.ts", STORE), ("src/main.ts", MAIN)]
}

fn code(root: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_code-belt"))
        .env("CODE_BELT_SESSIONS", "call")
        .current_dir(root)
        .args(args)
        .output()
        .expect("Code Belt starts")
}

fn text_of(output: &Output) -> String {
    String::from_utf8(output.stdout.clone()).expect("the answer is UTF-8")
}

fn first_line(text: &str) -> &str {
    text.lines().next().unwrap_or_default()
}

fn path(root: &Path) -> &str {
    root.to_str().expect("workspace path is UTF-8")
}

/// The line that `show` gives for one declaration: its place, its kind, its lines and its head.
fn about_line(root: &Path, target: &str) -> String {
    let output = code(root, &["show", "--workspace", path(root), target]);
    assert_eq!(output.status.code(), Some(0), "show {target}");
    text_of(&output)
        .lines()
        .nth(1)
        .expect("the second line names the declaration")
        .to_owned()
}

#[test]
fn show_says_the_export_kind_lines_and_head_of_an_exported_declaration() {
    let root = workspace(&files(), true);
    assert_eq!(
        about_line(root.path(), "src/store.ts#unusedThing"),
        "src/store.ts:5:17  exported function · lines 5–5 · export function unusedThing(): void"
    );
}

#[test]
fn show_leaves_the_export_out_of_a_declaration_that_is_not_exported() {
    let root = workspace(&files(), true);
    assert_eq!(
        about_line(root.path(), "src/store.ts#localOnly"),
        "src/store.ts:6:10  function · lines 6–6 · function localOnly(): void"
    );
}

#[test]
fn can_delete_says_yes_on_its_first_line_when_nothing_refers_to_the_symbol() {
    let root = workspace(&files(), true);
    let output = code(
        root.path(),
        &[
            "can-delete",
            "--workspace",
            path(root.path()),
            "src/store.ts#unusedThing",
        ],
    );
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        first_line(&text_of(&output)),
        "yes: no reference to unusedThing in this workspace"
    );
}

#[test]
fn can_delete_says_no_with_the_count_of_references_on_its_first_line() {
    let root = workspace(&files(), true);
    let output = code(
        root.path(),
        &[
            "can-delete",
            "--workspace",
            path(root.path()),
            "src/store.ts#used",
        ],
    );
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(first_line(&text_of(&output)), "no: 2 references to used");
}

#[test]
fn can_delete_reads_the_answer_of_refs_for_the_same_target_in_text_and_json() {
    let root = workspace(&files(), true);
    let target = "src/store.ts#used";
    let refs = code(
        root.path(),
        &["refs", "--workspace", path(root.path()), target],
    );
    let deletion = code(
        root.path(),
        &["can-delete", "--workspace", path(root.path()), target],
    );
    assert_eq!(
        text_of(&deletion).split_once('\n').map(|(_, rest)| rest),
        Some(text_of(&refs).as_str()),
        "the lines after the verdict are the answer of refs"
    );
    let refs_json = code(
        root.path(),
        &["refs", "--workspace", path(root.path()), "--json", target],
    );
    let deletion_json = code(
        root.path(),
        &[
            "can-delete",
            "--workspace",
            path(root.path()),
            "--json",
            target,
        ],
    );
    assert_eq!(deletion_json.stdout, refs_json.stdout);
}

#[test]
fn describe_lists_can_delete_as_a_second_reading_of_refs() {
    let root = workspace(&[], false);
    let output = code(root.path(), &["describe", "--json"]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let described: serde_json::Value = serde_json::from_slice(&output.stdout).expect("describe JSON");
    assert_eq!(
        described["readings"],
        serde_json::json!([
            {"command":"code-belt can-delete", "of":"code-belt refs"}
        ])
    );
    let declared: serde_json::Value =
        serde_json::from_str(include_str!("../../contract/generated/operations.json")).expect("the committed operation list");
    assert_eq!(described["operations"], declared["operations"]);
    let text = code(root.path(), &["describe"]);
    assert_eq!(text.status.code(), Some(0), "{text:?}");
    assert!(
        text_of(&text)
            .lines()
            .any(|line| line == "  code-belt can-delete  second reading of code-belt refs")
    );
}

fn overlapping_projects(production: &str) -> tempfile::TempDir {
    workspace(
        &[
            ("app/src/api.ts", "export function run() { return 1; }"),
            ("test/mock.ts", "export function run() { return 2; }"),
            (
                "test/shared.ts",
                "import { run } from \"@api\";\nexport const result = run();",
            ),
            (
                "test/tsconfig.json",
                r#"{"compilerOptions":{"paths":{"@api":["./mock.ts"]}},"files":["mock.ts","shared.ts"]}"#,
            ),
            ("app/tsconfig.json", r#"{"files":["src/api.ts"]}"#),
            (
                "app/compiler.json",
                r#"{"compilerOptions":{"paths":{"@api":["./src/api.ts"]}}}"#,
            ),
            ("app/tsconfig.prod.json", production),
        ],
        false,
    )
}

#[test]
fn a_mock_in_the_open_project_cannot_disprove_a_production_reference() {
    let root = overlapping_projects(
        r#"{"compilerOptions":{"paths":{"@api":["./src/api.ts"]}},"files":["src/api.ts","../test/shared.ts"]}"#,
    );
    let output = code(root.path(), &["refs", "app/src/api.ts#run", "--json"]);
    assert_eq!(output.status.code(), Some(2), "{}", text_of(&output));
    let reply: serde_json::Value = serde_json::from_slice(&output.stdout).expect("refs JSON");
    assert_eq!(reply["coverage"]["gaps"].as_array().expect("gaps").len(), 1);
    let gaps = reply["coverage"]["gaps"].to_string();
    assert!(
        gaps.contains("app/tsconfig.prod.json") && gaps.contains("@api"),
        "{gaps}"
    );
    assert!(
        !reply["value"]["others"]
            .as_array()
            .expect("other places")
            .iter()
            .any(|item| item["span"]["file"] == "test/shared.ts" && item["verdict"]["kind"] == "other_symbol")
    );
}

#[test]
fn a_stricter_build_with_the_same_import_resolution_adds_no_gap() {
    let root = overlapping_projects(
        r#"{"extends":"../test/tsconfig.json","compilerOptions":{"strict":true,"noEmit":true},"files":["../test/shared.ts"]}"#,
    );
    let output = code(root.path(), &["refs", "app/src/api.ts#run", "--json"]);
    assert_eq!(output.status.code(), Some(0), "{}", text_of(&output));
}

#[test]
fn inherited_paths_leave_no_complete_deletion_rename_or_use_claim() {
    let root = overlapping_projects(r#"{"extends":"./compiler.json","include":["../test/**/*.ts"]}"#);
    let target = "app/src/api.ts#run";
    let questions: &[&[&str]] = &[
        &["can-delete", target, "--json"],
        &["unused", "app/src", "--json"],
        &["uses", "test/shared.ts#result", "--json"],
        &["change", "rename", target, "launch", "--json"],
    ];
    for args in questions {
        let output = code(root.path(), args);
        let reply = text_of(&output);
        assert_eq!(output.status.code(), Some(2), "{args:?} {reply}");
        assert!(
            reply.contains("app/tsconfig.prod.json") && reply.contains("@api"),
            "{args:?} {reply}"
        );
    }
}

#[test]
fn a_file_excluded_from_the_other_build_keeps_its_verdict() {
    let root =
        overlapping_projects(r#"{"extends":"./compiler.json","include":["../test/**/*.ts"],"exclude":["../test/shared.ts"]}"#);
    let output = code(root.path(), &["refs", "app/src/api.ts#run", "--json"]);
    assert_eq!(output.status.code(), Some(0), "{}", text_of(&output));
}
