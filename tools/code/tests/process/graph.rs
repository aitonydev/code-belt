//! The module edges of the approved example and its barrel, read through `refs` and `uses` on a file.
use std::path::Path;

use serde_json::{Value, json};

use crate::asking::{code, list, text};
use crate::keys::{make_fixture, workspace};

#[path = "graph/runtime_builtins.rs"]
mod runtime_builtins;

pub(crate) fn answer(root: &Path, args: &[&str], exit: i32) -> Value {
    let output = code(root, args);
    assert_eq!(output.status.code(), Some(exit), "{args:?}: {output:?}");
    serde_json::from_slice(&output.stdout).expect("one JSON answer")
}

pub(crate) fn incoming_edges(refs: &Value) -> Vec<(&str, &str)> {
    list(&refs["value"]["moduleEdges"])
        .iter()
        .map(|edge| (text(&edge["from"]["file"]), text(&edge["kind"])))
        .collect()
}

/// Whether a reach answer reaches `file`: the file is one of its reached files.
pub(crate) fn reaches(found: &Value, file: &str) -> bool {
    list(&found["value"]["reached"])
        .iter()
        .any(|item| text(&item["via"]["from"]["file"]) == file)
}

/// How many gaps of a verdict have the kind `kind`.
pub(crate) fn gaps_of_kind(found: &Value, kind: &str) -> usize {
    found["coverage"]["gaps"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|gap| gap["kind"] == kind)
        .count()
}

pub(crate) fn assert_unresolved_import(found: &Value, file: &str, specifier: &str) {
    assert_eq!(found["value"]["moduleEdges"], json!([]));
    let gaps = list(&found["coverage"]["gaps"]);
    assert_eq!(gaps.len(), 1, "{found}");
    let gap = gaps.first().unwrap_or(&Value::Null);
    assert_eq!(gap["kind"], "unresolved_import");
    assert_eq!(gap["file"], file);
    assert_eq!(gap["specifier"], specifier);
}

#[test]
fn graph_resolves_incoming_and_outgoing_edges_on_the_approved_example() {
    let root = make_fixture("approved-example");
    let store = "packages/core/src/store.ts";
    let refs = answer(root.path(), &["refs", store, "--json"], 0);
    assert_eq!(refs["kind"], "answered");
    assert_eq!(refs["value"]["target"]["file"], store);
    assert_eq!(
        incoming_edges(&refs),
        [
            ("packages/core/src/cache.ts", "type_only"),
            ("packages/core/src/generated/api.gen.ts", "import"),
            ("packages/core/src/index.ts", "re_export"),
            ("packages/core/src/index.ts", "type_only"),
            ("packages/core/src/store.test.ts", "import"),
            ("scripts/seed.ts", "import"),
            ("tools/report.ts", "import"),
        ]
    );

    let app = "packages/app/src/main.ts";
    let uses = answer(root.path(), &["uses", app, "--json"], 0);
    assert_eq!(uses["kind"], "answered");
    assert_eq!(uses["value"]["target"]["file"], app);
    let edges = list(&uses["value"]["moduleEdges"]);
    assert_eq!(edges.len(), 1);
    assert_eq!(edges[0]["from"]["file"], app);
    assert_eq!(edges[0]["from"]["start"]["line"], 1);
    assert_eq!(edges[0]["to"], "packages/core/src/index.ts");
    assert_eq!(edges[0]["origin"]["source"], "module_graph");
}

#[test]
fn graph_resolves_the_approved_barrel_and_its_three_importers() {
    let root = make_fixture("approved-example");
    let index = "packages/core/src/index.ts";
    let refs = answer(root.path(), &["refs", index, "--json"], 0);
    assert_eq!(
        incoming_edges(&refs),
        [
            ("packages/app/src/dynamic.ts", "import"),
            ("packages/app/src/legacy.js", "import"),
            ("packages/app/src/main.ts", "import"),
        ]
    );
    let uses = answer(root.path(), &["uses", index, "--json"], 0);
    let outgoing: Vec<_> = list(&uses["value"]["moduleEdges"])
        .iter()
        .map(|edge| (text(&edge["to"]), text(&edge["kind"])))
        .collect();
    assert_eq!(
        outgoing,
        [
            ("packages/core/src/store.ts", "re_export"),
            ("packages/core/src/store.ts", "type_only"),
            ("packages/core/src/cache.ts", "re_export"),
        ]
    );
}

#[test]
fn graph_answers_when_the_file_has_no_imports() {
    let root = workspace(&[("src/entry.ts", "export const item = 1;")], false);
    let found = answer(root.path(), &["uses", "src/entry.ts", "--json"], 0);
    assert_eq!(found["kind"], "answered");
    assert_eq!(found["value"]["moduleEdges"], json!([]));
}

#[test]
fn graph_reports_an_unresolved_edge() {
    let root = workspace(
        &[("src/entry.ts", "export { item } from './absent';")],
        false,
    );
    let found = answer(root.path(), &["uses", "src/entry.ts", "--json"], 2);
    assert_eq!(found["kind"], "incomplete");
    assert_unresolved_import(&found, "src/entry.ts", "./absent");
}

#[test]
fn graph_resolves_an_import_of_a_declaration_file_as_typescript_does() {
    let root = workspace(
        &[
            (
                "src/entry.ts",
                "import type { User } from './types';\nimport type { Shape } from './shape';\nexport type Both = User | Shape;\n",
            ),
            (
                "src/types/index.d.ts",
                "export interface User { name: string }\n",
            ),
            (
                "src/shape.d.ts",
                "export interface Shape { side: number }\n",
            ),
        ],
        false,
    );
    let found = answer(root.path(), &["uses", "src/entry.ts", "--json"], 0);
    let reached: Vec<_> = list(&found["value"]["moduleEdges"])
        .iter()
        .map(|edge| text(&edge["to"]))
        .collect();
    assert_eq!(
        reached,
        ["src/types/index.d.ts", "src/shape.d.ts"],
        "{found}"
    );
}

#[test]
fn graph_reads_literal_dynamic_imports_and_commonjs() {
    let root = workspace(
        &[
            (
                "src/entry.ts",
                "void import('./lazy.js');\nconst loaded = require('./cjs.cjs');\n",
            ),
            ("src/lazy.ts", "export const lazy = true;\n"),
            ("src/cjs.cjs", "module.exports = 1;\n"),
        ],
        false,
    );
    let found = answer(root.path(), &["uses", "src/entry.ts", "--json"], 0);
    let observed: Vec<_> = list(&found["value"]["moduleEdges"])
        .iter()
        .map(|edge| (text(&edge["to"]), text(&edge["kind"])))
        .collect();
    assert_eq!(
        observed,
        [("src/lazy.ts", "dynamic_import"), ("src/cjs.cjs", "import")]
    );
}

#[test]
fn graph_reports_a_gap_when_require_is_bound_locally() {
    let root = workspace(
        &[
            (
                "src/entry.ts",
                "const require = (path: string) => path;\nrequire('./local');\n",
            ),
            ("src/local.ts", "export const local = true;\n"),
        ],
        false,
    );
    let found = answer(root.path(), &["uses", "src/entry.ts", "--json"], 2);
    assert_unresolved_import(&found, "src/entry.ts", "./local");
}
