//! File facts are independent of declaration counts and require complete file evidence.

use serde_json::{Value, json};

use crate::asking::{list, path_with_tsrs};
use crate::graph::answer;
use crate::keys::{make_fixture, workspace};
use crate::pinned::pinned_fallow;

#[path = "unused_files/entries.rs"]
mod entries;

fn fact(file: &str) -> Value {
    json!({"file":file,"origin":{"source":"module_graph","program":{"name":"code-belt","version":"0.0.0"}}})
}

fn intake(entry: &str, source: &str) -> tempfile::TempDir {
    workspace(
        &[
            (
                "package.json",
                r#"{"name":"dead-code-intake","private":true}"#,
            ),
            (entry, source),
            ("src/used.ts", "export const used = 1;\n"),
            ("src/orphan.ts", "export const orphan = 2;\n"),
        ],
        false,
    )
}

#[test]
fn an_orphan_file_is_listed_once_while_an_imported_file_is_absent() {
    let root = intake(
        "src/main.ts",
        "import { used } from './used'; console.log(used);\n",
    );
    std::fs::write(
        root.path().join("src/orphan.ts"),
        "export const orphan = 2;\nexport const another = 3;\n",
    )
    .expect("two declarations in one orphan file");
    let orphan = answer(root.path(), &["unused", "src/orphan.ts", "--json"], 0);
    assert_eq!(
        orphan["value"]["unusedFiles"],
        json!([fact("src/orphan.ts")])
    );
    assert_eq!(list(&orphan["value"]["unused"]).len(), 2, "{orphan}");
    let used = answer(root.path(), &["unused", "src/used.ts", "--json"], 0);
    assert_eq!(used["value"]["unusedFiles"], json!([]), "{used}");
    let probe = answer(
        root.path(),
        &["probe", "dead-code", "--scope", "src/orphan.ts", "--json"],
        0,
    );
    let files: Vec<_> = list(&probe["value"]["sites"])
        .iter()
        .filter(|site| site["class"]["kind"] == "unused_file")
        .cloned()
        .collect();
    assert_eq!(
        files,
        vec![
            json!({"file":"src/orphan.ts","origin":fact("src/orphan.ts")["origin"],"place":{"kind":"module"},"class":{"kind":"unused_file"}})
        ]
    );
}

#[test]
fn a_test_filename_without_a_runner_does_not_invent_an_execution_entry() {
    let root = intake(
        "src/entry.test.ts",
        "import { used } from './used'; console.log(used);\n",
    );
    let found = answer(root.path(), &["unused", "src/entry.test.ts", "--json"], 0);
    assert_eq!(
        found["value"]["unusedFiles"],
        json!([fact("src/entry.test.ts")])
    );
}

#[test]
fn a_registered_bun_test_is_not_unused_without_an_incoming_import() {
    let root = intake(
        "src/entry.test.ts",
        "import { test, expect } from 'bun:test'; import { used } from './used'; test('uses a product export', () => expect(used).toBe(1));\n",
    );
    let found = answer(root.path(), &["unused", "src/entry.test.ts", "--json"], 0);
    assert_eq!(found["value"]["unusedFiles"], json!([]), "{found}");
    assert_eq!(found["coverage"]["population"], 1, "{found}");
}

#[test]
fn a_document_link_keeps_a_file_that_has_no_module_importer() {
    let root = intake(
        "src/main.ts",
        "import { used } from './used'; console.log(used);\n",
    );
    std::fs::write(root.path().join("guide.md"), "[keep](src/orphan.ts)\n").expect("a document reference");
    let found = answer(root.path(), &["unused", "src/orphan.ts", "--json"], 0);
    assert_eq!(found["value"]["unusedFiles"], json!([]), "{found}");
}

#[test]
fn missing_fallow_evidence_is_not_a_complete_empty_file_result() {
    let root = intake(
        "src/main.ts",
        "import { used } from './used'; console.log(used);\n",
    );
    let store = tempfile::tempdir().expect("an empty program store");
    let output = crate::asking::command()
        .args(["unused", "src/orphan.ts", "--json", "--workspace"])
        .arg(root.path())
        .env("PATH", path_with_tsrs())
        .env("XDG_DATA_HOME", store.path())
        .output()
        .expect("ask without the convention source");
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    let found: Value = serde_json::from_slice(&output.stdout).expect("one JSON outcome");
    assert_eq!(found["kind"], "incomplete", "{found}");
    assert!(
        list(&found["coverage"]["gaps"])
            .iter()
            .any(|gap| { gap["kind"] == "evidence_source_unavailable" && gap["program"] == pinned_fallow() }),
        "{found}"
    );
    assert_eq!(found["value"]["unusedFiles"], json!([]), "{found}");
}

#[test]
fn a_framework_route_is_kept_by_its_admitted_convention_use() {
    let root = workspace(
        &[
            (
                "package.json",
                r#"{"name":"entry-proof","private":true,"dependencies":{"expo-router":"4.0.0"}}"#,
            ),
            (
                "app.json",
                r#"{"expo":{"name":"entry-proof","slug":"entry-proof"}}"#,
            ),
            (
                "app/index.tsx",
                "export default function Home() { return null; }\n",
            ),
            (
                "node_modules/expo-router/package.json",
                r#"{"name":"expo-router","version":"4.0.0"}"#,
            ),
        ],
        false,
    );
    let found = answer(root.path(), &["unused", "app", "--json"], 0);
    assert_eq!(found["value"]["unusedFiles"], json!([]), "{found}");
    assert_eq!(found["value"]["frameworkUses"][0]["file"], "app/index.tsx");
}

#[test]
fn unexplained_framework_retention_keeps_the_file_undecided() {
    let root = make_fixture("astro");
    for folder in ["node_modules", ".astro"] {
        std::fs::create_dir_all(root.path().join(folder)).expect("installed framework fixture");
    }
    let found = answer(root.path(), &["unused", "src/lib", "--json"], 2);
    assert_eq!(found["value"]["unusedFiles"], json!([]), "{found}");
    assert!(
        list(&found["coverage"]["gaps"])
            .iter()
            .any(|gap| { gap["kind"] == "sources_disagree" && gap["file"] == "src/lib/format.ts" && gap["at"] == json!([]) }),
        "{found}"
    );
}

#[test]
fn a_document_gap_keeps_in_doubt_only_a_file_that_the_document_spells() {
    let root = intake(
        "src/main.ts",
        "import { used } from './used'; console.log(used);\n",
    );
    let readme = root.path().join("README.md");
    std::fs::write(&readme, "Read [the guide](/guide/missing).\n").expect("a document");
    let settled = answer(root.path(), &["unused", "src", "--json"], 0);
    // Nothing runs `src/main.ts` in this package, so it is a file without use as the orphan is.
    assert_eq!(
        settled["value"]["unusedFiles"],
        json!([fact("src/main.ts"), fact("src/orphan.ts")]),
        "{settled}"
    );

    std::fs::write(&readme, "Read [the guide](/guide/orphan).\n").expect("a document");
    let doubted = answer(root.path(), &["unused", "src", "--json"], 2);
    assert_eq!(
        doubted["value"]["unusedFiles"],
        json!([fact("src/main.ts")]),
        "{doubted}"
    );
    assert_eq!(
        doubted["coverage"]["gaps"][0]["file"], "README.md",
        "{doubted}"
    );
}
