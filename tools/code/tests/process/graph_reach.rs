//! Reach: the files and tests that depend on a change, the declarations a Git change selects, and
//! the gap that a worktree differing from the selected snapshot leaves.

use std::path::Path;
use std::process::Command;

use serde_json::{Value, json};

use crate::asking::list;
use crate::graph::answer;
use crate::keys::{make_fixture, workspace};

#[path = "graph_reach_fallow.rs"]
mod fallow;

#[test]
fn reach_names_the_tests_and_the_shortest_paths() {
    let root = make_fixture("approved-example");
    std::fs::create_dir(root.path().join("node_modules")).expect("installed packages");
    for package in ["app", "core"] {
        std::fs::write(
            root.path()
                .join("packages")
                .join(package)
                .join("package.json"),
            format!(r#"{{"name":"@fix/{package}","private":true}}"#),
        )
        .expect("a workspace manifest");
    }
    let changed = "packages/core/src/store.ts";
    let found = answer(root.path(), &["reach", "--file", changed, "--json"], 0);
    assert_eq!(found["kind"], "answered");
    let value = &found["value"];
    assert_eq!(value["tests"], json!(["packages/core/src/store.test.ts"]));
    let reached: Vec<_> = list(&value["reached"])
        .iter()
        .map(|item| {
            (
                crate::asking::text(&item["via"]["from"]["file"]),
                item["depth"].as_u64().expect("depth"),
            )
        })
        .collect();
    assert_eq!(
        reached,
        [
            ("packages/core/src/cache.ts", 1),
            ("packages/core/src/generated/api.gen.ts", 1),
            ("packages/core/src/index.ts", 1),
            ("packages/core/src/store.test.ts", 1),
            ("scripts/seed.ts", 1),
            ("tools/report.ts", 1),
            ("packages/app/src/dynamic.ts", 2),
            ("packages/app/src/legacy.js", 2),
            ("packages/app/src/main.ts", 2),
        ]
    );
    let args = ["reach", "--file", changed, "--depth", "direct", "--json"];
    let direct = answer(root.path(), &args, 0);
    assert_eq!(list(&direct["value"]["reached"]).len(), 6);
}

fn fixture_git(root: &Path, arguments: &[&str]) {
    let added = Command::new("git")
        .args(arguments)
        .env_remove("GIT_DIR")
        .env_remove("GIT_INDEX_FILE")
        .env_remove("GIT_WORK_TREE")
        .env("GIT_AUTHOR_NAME", "Code Belt Fixture")
        .env("GIT_AUTHOR_EMAIL", "code-fixture@example.invalid")
        .env("GIT_COMMITTER_NAME", "Code Belt Fixture")
        .env("GIT_COMMITTER_EMAIL", "code-fixture@example.invalid")
        .current_dir(root)
        .output()
        .expect("run Git in the fixture");
    assert!(added.status.success(), "{added:?}");
}

pub(crate) fn stage(root: &Path, path: &str, new_text: &str) {
    std::fs::write(root.join(path), new_text).expect("edit the source");
    fixture_git(root, &["add", "--", path]);
}

#[test]
fn reach_reads_staged_declarations_and_skips_formatting() {
    let root = workspace(
        &[
            (
                "src/entry.ts",
                "export function item() { return 1; }\nexport const other = true;\n",
            ),
            (
                "src/entry.test.ts",
                "import { item } from './entry';\nitem();\n",
            ),
        ],
        true,
    );
    stage(
        root.path(),
        "src/entry.ts",
        "export function item() { return 2; }\nexport  const other=true;\n",
    );
    let result = answer(root.path(), &["reach", "--staged", "--json"], 0);
    let changed = list(&result["value"]["changed"]);
    assert_eq!(changed.len(), 1);
    assert_eq!(changed[0]["name"], json!(["item"]));
    assert_eq!(changed[0]["change"]["kind"], "body_changed");
    assert_eq!(result["value"]["tests"], json!(["src/entry.test.ts"]));
}

#[test]
fn reach_reads_a_committed_range_and_names_the_rename() {
    let root = workspace(
        &[("src/entry.ts", "export function old() { return 1; }\n")],
        true,
    );
    stage(
        root.path(),
        "src/entry.ts",
        "export function renamed() { return 1; }\n",
    );
    fixture_git(root.path(), &["commit", "-m", "rename"]);
    let result = answer(root.path(), &["reach", "HEAD~1..HEAD", "--json"], 0);
    let changed = list(&result["value"]["changed"]);
    assert_eq!(changed.len(), 1);
    assert_eq!(changed[0]["name"], json!(["renamed"]));
    assert_eq!(
        changed[0]["change"],
        json!({"kind":"renamed","from":["old"]})
    );
}

#[test]
fn reach_does_not_claim_complete_coverage_for_a_dirty_worktree() {
    let root = workspace(
        &[("src/entry.ts", "export function item() { return 1; }\n")],
        true,
    );
    stage(
        root.path(),
        "src/entry.ts",
        "export function item() { return 2; }\n",
    );
    std::fs::write(
        root.path().join("src/entry.ts"),
        "export function item() { return 900; }\n",
    )
    .expect("unstaged change");
    let result = answer(root.path(), &["reach", "--staged", "--json"], 2);
    let changed = list(&result["value"]["changed"]);
    assert_eq!(changed.len(), 1);
    assert_eq!(
        changed[0]["declaration"]["lineText"],
        "export function item() { return 2; }"
    );
    assert_eq!(result["coverage"]["gaps"][0]["file"], "src/entry.ts");
    assert_eq!(result["coverage"]["gaps"][0]["kind"], "no_verdict");
}

#[test]
fn reach_names_the_test_that_imported_a_deleted_file() {
    let root = workspace(
        &[
            (
                "src/entry.ts",
                "export function item() { return 1; }\nexport const other = true;\n",
            ),
            (
                "src/entry.test.ts",
                "import { item } from './entry';\nitem();\n",
            ),
        ],
        true,
    );
    std::fs::remove_file(root.path().join("src/entry.ts")).expect("delete the source");
    fixture_git(root.path(), &["add", "--", "src/entry.ts"]);
    let result = answer(root.path(), &["reach", "--staged", "--json"], 2);
    let changed: Vec<_> = list(&result["value"]["changed"])
        .iter()
        .map(|item| (item["name"].clone(), item["change"]["kind"].clone()))
        .collect();
    assert_eq!(
        changed,
        [
            (json!(["item"]), json!("removed")),
            (json!(["other"]), json!("removed")),
        ]
    );
    assert_reached_before(&result, "src/entry.test.ts", "src/entry.ts");
    assert_eq!(
        result["coverage"]["gaps"],
        json!([{
            "kind": "unresolved_import",
            "file": "src/entry.test.ts",
            "at": [{"line": 1, "column": 22}],
            "specifier": "./entry"
        }])
    );
}

fn assert_reached_before(result: &Value, test: &str, deleted: &str) {
    assert_eq!(result["value"]["tests"], json!([test]), "{result}");
    let reached = list(&result["value"]["reached"]);
    assert_eq!(reached.len(), 1, "{result}");
    let entry = &reached[0];
    assert_eq!(entry["before"], true);
    assert_eq!(entry["via"]["from"]["file"], test);
    assert_eq!(entry["via"]["to"], deleted);
}

#[test]
fn reach_keeps_both_sides_of_a_renamed_module_without_splicing_paths() {
    let root = workspace(
        &[
            ("src/old/entry.ts", "export const item = true;\n"),
            ("src/old/adapter.ts", "export { item } from './entry';\n"),
            (
                "src/old.test.ts",
                "import { item } from './old/adapter';\nitem;\n",
            ),
            ("src/new/adapter.ts", "export const existing = true;\n"),
            ("src/new.test.ts", "import './new/adapter';\n"),
        ],
        true,
    );
    std::fs::rename(
        root.path().join("src/old/entry.ts"),
        root.path().join("src/new/entry.ts"),
    )
    .expect("move the entry");
    fixture_git(
        root.path(),
        &["add", "--", "src/old/entry.ts", "src/new/entry.ts"],
    );
    stage(
        root.path(),
        "src/old/adapter.ts",
        "export const legacy = true;\n",
    );
    stage(
        root.path(),
        "src/new/adapter.ts",
        "export { item } from './entry';\n",
    );
    let result = answer(root.path(), &["reach", "--staged", "--json"], 0);
    assert_eq!(
        result["value"]["tests"],
        json!(["src/new.test.ts", "src/old.test.ts"])
    );
    let reached = list(&result["value"]["reached"]);
    assert_eq!(reached.len(), 2);
    assert!(reached.iter().all(|entry| entry["before"].is_null()));
}

#[test]
fn reach_reports_the_historical_edge_when_deletion_redirects_resolution() {
    let root = workspace(
        &[
            ("src/dep.ts", "export const item = 1;\n"),
            ("src/dep.js", "export const item = 2;\n"),
            (
                "src/dep.test.ts",
                "import { item } from './dep.js';\nitem();\n",
            ),
        ],
        true,
    );
    let before = answer(root.path(), &["uses", "src/dep.test.ts", "--json"], 0);
    assert_eq!(before["value"]["moduleEdges"][0]["to"], "src/dep.ts");
    fixture_git(root.path(), &["rm", "--", "src/dep.ts"]);
    fixture_git(
        root.path(),
        &["commit", "-m", "remove the TypeScript target"],
    );
    let after = answer(root.path(), &["uses", "src/dep.test.ts", "--json"], 0);
    assert_eq!(after["value"]["moduleEdges"][0]["to"], "src/dep.js");

    let result = answer(root.path(), &["reach", "HEAD~1..HEAD", "--json"], 0);
    assert_eq!(result["kind"], "answered");
    assert_eq!(result["value"]["tests"], json!(["src/dep.test.ts"]));
    let reached = list(&result["value"]["reached"]);
    assert_eq!(reached.len(), 1, "{result}");
    assert_eq!(reached[0]["before"], true);
    assert_eq!(reached[0]["via"]["from"]["file"], "src/dep.test.ts");
    assert_eq!(reached[0]["via"]["to"], "src/dep.ts");
}

#[test]
fn git_reach_names_the_rust_test_file_that_imported_a_deleted_module() {
    const MANIFEST: &str = "[package]\nname = \"prior-module\"\nversion = \"0.0.0\"\nedition = \"2024\"\n";
    let root = workspace(
        &[
            ("Cargo.toml", MANIFEST),
            (
                "src/lib.rs",
                "mod stored;\n#[cfg(test)]\nmod tests {\n  use crate::stored::count;\n  #[test]\n  fn counts() { assert_eq!(count(), 1); }\n}\n",
            ),
            ("src/stored.rs", "pub fn count() -> u32 { 1 }\n"),
        ],
        true,
    );
    std::fs::remove_file(root.path().join("src/stored.rs")).expect("delete the module");
    fixture_git(root.path(), &["add", "--", "src/stored.rs"]);
    let result = answer(root.path(), &["reach", "--staged", "--json"], 2);
    assert_reached_before(&result, "src/lib.rs", "src/stored.rs");
    assert!(
        list(&result["coverage"]["gaps"])
            .iter()
            .any(|gap| gap["kind"] == "unresolved_import" && gap["specifier"] == "stored")
    );

    stage(
        root.path(),
        "Cargo.toml",
        &MANIFEST.replace("0.0.0", "0.0.1"),
    );
    let changed_metadata = answer(root.path(), &["reach", "--staged", "--json"], 2);
    assert_eq!(changed_metadata["value"]["tests"], json!([]));
    assert!(
        list(&changed_metadata["coverage"]["gaps"])
            .iter()
            .any(|gap| {
                gap["file"] == "src/stored.rs"
                    && gap["reason"] == "the earlier Rust graph needs a different Cargo target inventory"
            })
    );
}
