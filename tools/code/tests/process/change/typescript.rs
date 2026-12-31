//! The TypeScript rename on a workspace that the compiler checks: the exact edits with an unowned
//! file, the refusals that write nothing, the redaction of a diagnostic, and a failed check that
//! keeps every edit and its receipt.

use std::path::Path;

use serde_json::Value;

use super::{assert_check_output, assert_failed_check, call, manifest, receipts};
use crate::asking::{list, text};

pub(super) const TS_FILES: [(&str, &str); 3] = [
    (
        "src/api.ts",
        "export function source(): number { return 1; }\n",
    ),
    (
        "src/main.ts",
        "import { source } from './api';\nexport const result = source();\n",
    ),
    (
        "loose.ts",
        "import { source } from './src/api';\nexport const loose = source();\n",
    ),
];

pub(super) fn typescript_rename(root: &Path, state: &Path, name: &str) -> (Option<i32>, Value) {
    let output = call(
        root,
        state,
        &[
            "change",
            "rename",
            "src/api.ts#source",
            name,
            "--apply",
            "--json",
        ],
        None,
        &[],
    );
    (
        output.status.code(),
        serde_json::from_slice(&output.stdout).expect("JSON"),
    )
}

fn typescript_bytes(root: &Path) -> Vec<Vec<u8>> {
    ["src/api.ts", "src/main.ts", "loose.ts", "tsconfig.json"]
        .iter()
        .map(|file| std::fs::read(root.join(file)).expect("fixture file"))
        .collect()
}

/// The answer of renaming `source` in the base files with `extra` beside them, which must name
/// only `loose.ts`, the unowned file the rename edits, as a limit.
fn renamed_with(extra: &[(&str, &str)]) -> Value {
    let mut files = TS_FILES.to_vec();
    files.extend_from_slice(extra);
    let root = crate::keys::workspace(&files, true);
    let state = tempfile::tempdir().expect("a state folder");
    let (code, answer) = typescript_rename(root.path(), state.path(), "assist");
    assert_eq!(code, Some(2), "{answer}");
    let gaps = list(&answer["coverage"]["gaps"]);
    assert_eq!(
        gaps.len(),
        1,
        "only the unowned file the rename edits: {answer}"
    );
    assert_eq!(gaps[0]["file"], "loose.ts", "{answer}");
    answer
}

#[test]
fn an_unowned_file_that_reads_no_workspace_file_is_checked_but_limits_nothing() {
    let answer = renamed_with(&[(
        "tool.config.mjs",
        "const config = { plugins: {} };\n\nexport default config;\n",
    )]);
    let by = text(&answer["value"]["done"]["verification"]["by"]);
    assert!(
        by.contains("./tool.config.mjs"),
        "the file is still checked: {answer}"
    );
}

#[test]
fn an_unowned_file_that_reads_only_files_the_change_leaves_alone_limits_nothing() {
    renamed_with(&[
        ("src/other.ts", "export const other = 1;\n"),
        (
            "lint.config.ts",
            "import { other } from './src/other';\n\nexport default { other };\n",
        ),
    ]);
}

#[test]
fn typescript_rename_applies_the_exact_key_including_the_unowned_file() {
    let root = crate::keys::workspace(&TS_FILES, true);
    let state = tempfile::tempdir().expect("a state folder");
    let (code, answer) = typescript_rename(root.path(), state.path(), "assist");
    assert_eq!(code, Some(2), "{answer}");
    assert_eq!(answer["value"]["effected"], "applied");
    assert_eq!(answer["coverage"]["gaps"][0]["kind"], "unowned_file");
    assert_eq!(answer["coverage"]["gaps"][0]["file"], "loose.ts");
    for (file, expected) in [
        (
            "src/api.ts",
            "export function assist(): number { return 1; }\n",
        ),
        (
            "src/main.ts",
            "import { assist } from './api';\nexport const result = assist();\n",
        ),
        (
            "loose.ts",
            "import { assist } from './src/api';\nexport const loose = assist();\n",
        ),
    ] {
        assert_eq!(
            std::fs::read_to_string(root.path().join(file)).expect("file"),
            expected
        );
    }
}

#[test]
fn a_failed_check_after_an_unowned_edit_keeps_every_edit_and_its_receipt() {
    let root = crate::keys::workspace(&TS_FILES, true);
    let state = tempfile::tempdir().expect("a state folder");
    let original = std::fs::read(root.path().join("loose.ts")).expect("the unowned file");
    // The rewrite adds a type error to `src/main.ts` and to the unowned `loose.ts`.
    let (code, answer) = super::rewrite::rewrite_in(
        "typescript",
        root.path(),
        state.path(),
        "source()",
        "source().nope",
        &["--apply"],
    );
    assert_failed_check(code, &answer);
    assert_check_output(&answer, "nope");
    assert_eq!(answer["value"]["done"]["unresolved"], serde_json::json!([]));
    // The edits stay: nothing is restored.
    for file in ["src/main.ts", "loose.ts"] {
        let written = std::fs::read_to_string(root.path().join(file)).expect("a file");
        assert!(written.contains(".nope"), "{file}");
    }
    // The receipt keeps the bytes that the change replaced.
    let receipt = text(&answer["value"]["done"]["recovery"]["receipt"]).to_owned();
    let kept = manifest(state.path(), &receipt);
    assert_eq!(kept["files"][0]["file"], "loose.ts");
    let bytes = std::fs::read(receipts(state.path()).join(&receipt).join("0.bytes")).expect("the kept bytes");
    assert_eq!(bytes, original);
}

#[test]
fn typescript_taken_name_is_refused_without_changing_any_file() {
    let root = crate::keys::workspace(&TS_FILES, true);
    let state = tempfile::tempdir().expect("a state folder");
    let before = typescript_bytes(root.path());
    let (code, answer) = typescript_rename(root.path(), state.path(), "result");
    assert_eq!(code, Some(3), "{answer}");
    assert_eq!(answer["refusal"]["why"]["kind"], "name_taken", "{answer}");
    assert_eq!(typescript_bytes(root.path()), before);
    assert!(
        !receipts(state.path()).exists(),
        "a refused change keeps no receipt"
    );
}

#[test]
fn a_failed_check_on_an_ignored_unowned_target_keeps_its_edit() {
    let root = crate::keys::workspace(&TS_FILES, true);
    let state = tempfile::tempdir().expect("a state folder");
    std::fs::write(root.path().join(".gitignore"), "loose.ts\n").expect("ignore");
    std::fs::write(
        root.path().join("loose.ts"),
        "export function orphan(): number { return 1; }\n",
    )
    .expect("an ignored target");
    let (code, answer) = super::rewrite::rewrite_in(
        "typescript",
        root.path(),
        state.path(),
        "return 1",
        "return 'wrong'",
        &["--apply", "--scope", "loose.ts"],
    );
    assert_failed_check(code, &answer);
    assert!(
        std::fs::read_to_string(root.path().join("loose.ts"))
            .expect("loose")
            .contains("wrong")
    );
}

#[test]
fn compiler_diagnostics_are_redacted_and_the_failed_check_keeps_its_edits() {
    let root = crate::keys::workspace(&TS_FILES, true);
    let state = tempfile::tempdir().expect("a state folder");
    let token = format!("ghp_{}", "k3".repeat(18));
    std::fs::write(
        root.path().join("loose.ts"),
        "export const secret: 'allowed' = 'allowed';\n",
    )
    .expect("a constant that the rewrite turns into the token");
    let (code, answer) = super::rewrite::rewrite_in(
        "typescript",
        root.path(),
        state.path(),
        "export const secret: 'allowed' = 'allowed'",
        &format!("export const secret: 'allowed' = '{token}'"),
        &["--apply"],
    );
    assert_eq!(code, Some(2), "{answer}");
    let output = text(&answer["value"]["done"]["verification"]["output"]);
    assert!(
        !output.contains(&token),
        "a diagnostic must redact source literals: {output}"
    );
    assert!(output.contains("[REDACTED:GITHUB_TOKEN]"), "{answer}");
}

#[test]
fn typescript_dollar_identifiers_use_the_language_grammar() {
    let root = crate::keys::workspace(&TS_FILES, true);
    let state = tempfile::tempdir().expect("a state folder");
    let (code, answer) = typescript_rename(root.path(), state.path(), "$assist");
    assert_eq!(code, Some(2), "{answer}");
    assert_eq!(
        std::fs::read_to_string(root.path().join("src/api.ts")).expect("source"),
        "export function $assist(): number { return 1; }\n"
    );
}

#[test]
fn typescript_plan_matches_the_hand_checked_edit_key_and_writes_nothing() {
    let root = crate::keys::workspace(&TS_FILES, true);
    let state = tempfile::tempdir().expect("a state folder");
    let before = typescript_bytes(root.path());
    let output = call(
        root.path(),
        state.path(),
        &["change", "rename", "src/api.ts#source", "assist", "--json"],
        None,
        &[],
    );
    let answer: Value = serde_json::from_slice(&output.stdout).expect("JSON");
    assert_eq!(output.status.code(), Some(0), "{answer}");
    assert_eq!(answer["value"]["effected"], "planned");
    assert_eq!(
        super::edits(&answer["value"]["plan"]["edits"]),
        [
            "loose.ts:1:10-16=assist",
            "loose.ts:2:22-28=assist",
            "src/api.ts:1:17-23=assist",
            "src/main.ts:1:10-16=assist",
            "src/main.ts:2:23-29=assist",
        ]
    );
    assert_eq!(typescript_bytes(root.path()), before);
    assert!(!receipts(state.path()).exists());
    assert_eq!(list(&answer["value"]["plan"]["files"]).len(), 3);
}

/// Renames `target` to `name` in a JavaScript workspace of `files` with the project config
/// `project`, or none, and gives the exit code and the answer.
fn javascript_rename(
    files: &[(&str, &str)],
    project: Option<&str>,
    (target, name): (&str, &str),
) -> (tempfile::TempDir, Option<i32>, Value) {
    let root = crate::keys::workspace(files, true);
    let config = root.path().join("tsconfig.json");
    match project {
        Some(options) => std::fs::write(config, options).expect("project options"),
        None => std::fs::remove_file(config).expect("no project config"),
    }
    let state = tempfile::tempdir().expect("a state folder");
    let output = call(
        root.path(),
        state.path(),
        &["change", "rename", target, name, "--apply", "--json"],
        None,
        &[],
    );
    let answer = serde_json::from_slice(&output.stdout).expect("JSON");
    (root, output.status.code(), answer)
}

#[test]
fn a_javascript_file_that_no_config_governs_is_checked_and_limits_nothing() {
    let files = [
        (
            "lib/params.js",
            "function accept(text) { return text.trim(); }\nexports.normal = function (text) { return accept(text); };\n",
        ),
        (
            "examples/run.js",
            "var params = require('../lib/params');\nconsole.log(params.normal(' a '));\n",
        ),
    ];
    let (_root, code, answer) = javascript_rename(&files, None, ("lib/params.js#accept", "parse"));
    assert_eq!(code, Some(0), "{answer}");
    assert!(
        answer["coverage"]["gaps"]
            .as_array()
            .is_none_or(Vec::is_empty),
        "{answer}"
    );
    let by = text(&answer["value"]["done"]["verification"]["by"]);
    assert!(
        by.contains("./examples/run.js"),
        "the file is still checked: {answer}"
    );
}

/// Renames `compile`, a `CommonJS` export of `src/utils.js`, in a checked JavaScript project with
/// the files beside it, and gives the exit code and the answer.
fn commonjs_rename(files: &[(&str, &str)]) -> (tempfile::TempDir, Option<i32>, Value) {
    let mut all = vec![(
        "src/utils.js",
        "exports.compile = function (value) { return value; };\n",
    )];
    all.extend_from_slice(files);
    javascript_rename(
        &all,
        Some(CHECKED_JAVASCRIPT),
        ("src/utils.js#compile", "compileValue"),
    )
}

/// The options of a checked JavaScript project of `src`.
const CHECKED_JAVASCRIPT: &str = r#"{"compilerOptions":{"allowJs":true,"checkJs":true,"module":"commonjs","target":"es2022","noEmit":true},"include":["src"]}"#;

#[test]
fn a_commonjs_rename_renames_each_property_read_and_leaves_local_bindings() {
    let app = "var compile = require('./utils').compile;\nexports.run = function () { return compile(1); };\n";
    let use_ = "var utils = require('./utils');\nexports.go = function () { return utils.compile(2); };\n";
    let (root, code, answer) = commonjs_rename(&[("src/app.js", app), ("src/use.js", use_)]);
    assert_eq!(code, Some(0), "{answer}");
    for (file, expected) in [
        (
            "src/utils.js",
            "exports.compileValue = function (value) { return value; };\n",
        ),
        ("src/app.js", &app.replace(").compile;", ").compileValue;")),
        (
            "src/use.js",
            &use_.replace("utils.compile(", "utils.compileValue("),
        ),
    ] {
        assert_eq!(
            std::fs::read_to_string(root.path().join(file)).expect("file"),
            expected,
            "{file}"
        );
    }
}

#[test]
fn a_commonjs_rename_renames_a_destructured_read_with_its_uses() {
    let destructured = "var { compile } = require('./utils');\nexports.run = function () { return compile(1); };\n";
    let (root, code, answer) = commonjs_rename(&[("src/app.js", destructured)]);
    assert_eq!(code, Some(0), "{answer}");
    assert_eq!(
        std::fs::read_to_string(root.path().join("src/app.js")).expect("file"),
        destructured.replace("compile", "compileValue")
    );
}

/// The files after the rename of `area` to `size` where it is declared.
fn area_renamed(files: &[(&str, &str)], project: Option<&str>, target: &str) -> Vec<String> {
    let (root, code, answer) = javascript_rename(files, project, (target, "size"));
    assert_eq!(code, Some(0), "{answer}");
    files
        .iter()
        .map(|(file, _)| std::fs::read_to_string(root.path().join(file)).expect("file"))
        .collect()
}

#[test]
fn a_name_that_a_commonjs_module_exports_is_renamed_in_every_file_that_takes_it() {
    let files = [
        (
            "lib/shape.js",
            "function area(side) { return side * side; }\nmodule.exports = { area, unit: 1 };\n",
        ),
        (
            "lib/taken.js",
            "const { area } = require('./shape');\nmodule.exports = { twice: () => area(2) + area(3) };\n",
        ),
        (
            "lib/whole.js",
            "const shape = require('./shape');\nconst box = { area: 5 };\nmodule.exports = shape.area(1) + box.area;\n",
        ),
    ];
    let expected = [
        files[0].1.replace("area", "size"),
        files[1].1.replace("area", "size"),
        files[2].1.replace("shape.area", "shape.size"),
    ];
    assert_eq!(area_renamed(&files, None, "lib/shape.js#area"), expected);
}

#[test]
fn a_name_that_an_export_list_gives_is_renamed_through_each_import_and_re_export() {
    let files = [
        (
            "src/shape.ts",
            "function area(side: number) { return side * side; }\nexport { area };\n",
        ),
        ("src/index.ts", "export { area } from './shape';\n"),
        (
            "src/use.ts",
            "import { area } from './index';\nexport const box = { area };\nexport const twice = area(2);\n",
        ),
        (
            "src/other.ts",
            "import { area as measure } from './shape';\nexport const once = measure(1);\n",
        ),
    ];
    let expected = [
        files[0].1.replace("area", "size"),
        files[1].1.replace("area", "size"),
        "import { size } from './index';\nexport const box = { area: size };\nexport const twice = size(2);\n".to_owned(),
        files[3].1.replace("area", "size"),
    ];
    let project = r#"{"compilerOptions":{"module":"esnext","moduleResolution":"bundler","target":"es2022","strict":true,"noEmit":true},"include":["src"]}"#;
    assert_eq!(
        area_renamed(&files, Some(project), "src/shape.ts#area"),
        expected
    );
}

/// tsrs finds a member assigned to a prototype and will not rename it; TypeScript 6 does.
#[test]
fn a_member_that_tsrs_finds_and_cannot_rename_is_renamed_by_typescript_6() {
    let view = "function View() {}\nView.prototype.lookup = function lookup(name) { return name; };\nView.prototype.render = function () { return this.lookup(1); };\nmodule.exports = View;\n";
    let (root, code, answer) = javascript_rename(
        &[("src/view.js", view)],
        Some(CHECKED_JAVASCRIPT),
        ("src/view.js#View.lookup", "findFile"),
    );
    assert_eq!(code, Some(0), "{answer}");
    assert_eq!(answer["value"]["effected"], "applied", "{answer}");
    assert_eq!(
        std::fs::read_to_string(root.path().join("src/view.js")).expect("file"),
        view.replace("prototype.lookup", "prototype.findFile")
            .replace("this.lookup", "this.findFile")
    );
}
