//! The TypeScript project graph of a rename: the include list of the project, a referenced config,
//! and a custom project name that supplies ownership without a coverage gap.

use std::path::Path;

use serde_json::Value;

use super::typescript::{TS_FILES, typescript_rename};
use crate::asking::text;

fn edit_project(root: &Path, field: &str, value: Value) {
    let path = root.join("tsconfig.json");
    let mut project: Value = serde_json::from_slice(&std::fs::read(&path).expect("config")).expect("JSON");
    project[field] = value;
    std::fs::write(path, project.to_string()).expect("project config");
}

fn referenced_project(root: &Path, config: &str) {
    edit_project(
        root,
        "references",
        serde_json::json!([{ "path": "tooling/tsconfig.build.json" }]),
    );
    std::fs::create_dir(root.join("tooling")).expect("project directory");
    std::fs::write(root.join("tooling/tsconfig.build.json"), config).expect("referenced config");
}

/// A workspace whose project owns every source file, and a state folder.
fn owned_workspace() -> (tempfile::TempDir, tempfile::TempDir) {
    let root = crate::keys::workspace(&TS_FILES, true);
    let state = tempfile::tempdir().expect("a state folder");
    edit_project(
        root.path(),
        "include",
        serde_json::json!(["src", "loose.ts"]),
    );
    (root, state)
}

fn assert_applied(code: Option<i32>, answer: &Value) {
    assert_eq!(code, Some(0), "{answer}");
    assert_eq!(answer["kind"], "answered");
    assert_eq!(answer["value"]["effected"], "applied");
}

#[test]
fn typescript_all_owned_files_are_verified_without_a_coverage_gap() {
    let (root, state) = owned_workspace();
    let (code, answer) = typescript_rename(root.path(), state.path(), "assist");
    assert_applied(code, &answer);
    assert_eq!(
        answer["value"]["done"]["verification"]["kind"], "passed",
        "{answer}"
    );
}

#[test]
fn missing_referenced_declarations_that_the_change_did_not_add_keep_every_edit_and_its_receipt() {
    let root = crate::keys::workspace(&TS_FILES, true);
    let state = tempfile::tempdir().expect("a state folder");
    referenced_project(
        root.path(),
        r#"{"compilerOptions":{"strict":true,"target":"es2022","module":"esnext","moduleResolution":"bundler","composite":true,"rootDir":".."},"include":["../loose.ts","../src/api.ts"]}"#,
    );
    let (_, answer) = typescript_rename(root.path(), state.path(), "assist");
    // The project never built the declarations that it references, before the rename and after it.
    let verification = &answer["value"]["done"]["verification"];
    assert_eq!(verification["kind"], "passed", "{answer}");
    assert!(
        text(&verification["existing"]).contains("TS6305"),
        "{answer}"
    );
    // Nothing is restored: the edit stays in the file.
    let api = std::fs::read_to_string(root.path().join("src/api.ts")).expect("api");
    assert!(api.contains("assist") && !api.contains("source"), "{api}");
    let receipt = text(&answer["value"]["done"]["recovery"]["receipt"]);
    assert!(
        super::receipts(state.path())
            .join(receipt)
            .join("manifest.json")
            .is_file()
    );
}

#[test]
fn custom_named_project_references_supply_ownership_without_a_gap() {
    let root = crate::keys::workspace(&TS_FILES, true);
    let state = tempfile::tempdir().expect("a state folder");
    std::fs::write(
        root.path().join("loose.ts"),
        "export const independent = 1;\n",
    )
    .expect("independent project source");
    referenced_project(
        root.path(),
        r#"{"compilerOptions":{"strict":true,"target":"es2022","composite":true,"rootDir":".."},"files":["../loose.ts"]}"#,
    );
    let (code, answer) = typescript_rename(root.path(), state.path(), "assist");
    assert_applied(code, &answer);
}

/// The packages of `docs` are not installed, so the config that its own config extends is absent.
#[test]
fn a_project_whose_base_config_is_not_installed_leaves_the_change_checked() {
    let (root, state) = owned_workspace();
    let docs = root.path().join("docs");
    std::fs::create_dir_all(&docs).expect("docs");
    let config = "{\n  // Installed with the packages of this folder.\n  \"extends\": \"not-installed/strict\"\n}\n";
    std::fs::write(docs.join("tsconfig.json"), config).expect("a config");
    std::fs::write(docs.join("page.ts"), "export const page = 1;\n").expect("a page");
    let (code, answer) = typescript_rename(root.path(), state.path(), "assist");
    assert_applied(code, &answer);
    let verification = &answer["value"]["done"]["verification"];
    assert!(
        text(&verification["existing"]).contains("TS6053"),
        "{answer}"
    );
}

#[test]
fn a_missing_project_reference_names_the_config_entry_and_preserves_the_sources() {
    let root = crate::keys::workspace(&TS_FILES, true);
    let state = tempfile::tempdir().expect("a state folder");
    edit_project(
        root.path(),
        "references",
        serde_json::json!([{ "path": "./missing" }]),
    );
    let (code, answer) = typescript_rename(root.path(), state.path(), "assist");
    assert_eq!(code, Some(3), "{answer}");
    let why = &answer["refusal"]["why"];
    assert_eq!(why["kind"], "check_not_run", "{answer}");
    assert!(!text(&why["check"]).contains("--showConfig"), "{answer}");
    let output = text(&why["output"]);
    assert!(
        output.contains("tsconfig.json") && output.contains("references[0].path"),
        "{answer}"
    );
    assert!(output.contains("--workspace"), "{answer}");
    for (path, original) in TS_FILES {
        assert_eq!(
            std::fs::read_to_string(root.path().join(path)).expect("source"),
            original
        );
    }
}
