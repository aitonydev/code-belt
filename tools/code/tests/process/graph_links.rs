//! The file edges that are not resolved by a plain specifier: links outside the workspace, the
//! file identity of a workspace link, conditional package exports, and configuration read from
//! outside the workspace or invalid.

use serde_json::json;

use crate::asking::list;
use crate::graph::{answer, assert_unresolved_import, incoming_edges};
use crate::keys::workspace;

#[test]
fn reach_follows_inline_typescript_import_types() {
    let root = workspace(
        &[
            ("src/dep.ts", "export type Shape = { width: number };\n"),
            (
                "src/consumer.test.ts",
                "export type Subject = import('./dep').Shape;\n",
            ),
        ],
        false,
    );
    let result = answer(root.path(), &["reach", "--file", "src/dep.ts", "--json"], 0);
    assert_eq!(result["kind"], "answered");
    assert_eq!(result["value"]["tests"], json!(["src/consumer.test.ts"]));
    let reached = list(&result["value"]["reached"]);
    assert_eq!(reached.len(), 1);
    assert_eq!(reached[0]["via"]["kind"], "type_only");
}

#[test]
fn graph_reports_an_unresolved_inline_typescript_import_type() {
    let root = workspace(
        &[(
            "src/consumer.ts",
            "export type Subject = import('./missing').Shape;\n",
        )],
        false,
    );
    let result = answer(root.path(), &["uses", "src/consumer.ts", "--json"], 2);
    assert_unresolved_import(&result, "src/consumer.ts", "./missing");
}

#[test]
fn reach_reports_an_unqualified_source_alongside_a_static_test_hit() {
    let root = workspace(
        &[
            ("src/entry.ts", "export const value = 1;\n"),
            ("src/entry.test.ts", "import './entry';\n"),
            (
                "src/Panel.vue",
                "<script setup>import './entry';</script>\n",
            ),
        ],
        false,
    );
    let result = answer(
        root.path(),
        &["reach", "--file", "src/entry.ts", "--json"],
        2,
    );
    assert_eq!(result["kind"], "incomplete");
    assert_eq!(result["value"]["tests"], json!(["src/entry.test.ts"]));
    let gaps = list(&result["coverage"]["gaps"]);
    assert_eq!(gaps.len(), 2, "{result}");
    assert!(
        gaps.iter()
            .any(|gap| { gap["kind"] == "unread_language" && gap["file"] == "src/Panel.vue" && gap["language"] == "vue" })
    );
    let disagreement = gaps
        .iter()
        .find(|gap| gap["kind"] == "sources_disagree")
        .expect("the independent source comparison names its disagreement");
    assert_eq!(disagreement["file"], "src/Panel.vue");
    assert_eq!(disagreement["first"]["source"], "module_graph");
    assert_eq!(disagreement["second"]["source"], "convention_source");
}

#[test]
fn graph_leaves_a_link_outside_the_workspace_unresolved() {
    let root = workspace(&[("src/entry.ts", "import '../outside';\n")], false);
    let outside = workspace(
        &[("src/private.ts", "export const privateValue = 1;\n")],
        false,
    );
    std::os::unix::fs::symlink(
        outside.path().join("src/private.ts"),
        root.path().join("outside.ts"),
    )
    .expect("a symbolic link");
    let found = answer(root.path(), &["uses", "src/entry.ts", "--json"], 2);
    assert_eq!(found["value"]["moduleEdges"], json!([]));
    assert_eq!(found["coverage"]["gaps"][0]["kind"], "unresolved_import");
    assert_eq!(found["coverage"]["gaps"][0]["specifier"], "../outside");
}

#[test]
fn graph_uses_the_same_file_identity_for_a_workspace_link_and_its_target() {
    let root = workspace(
        &[
            ("src/entry.test.ts", "import { answer } from './linked';\n"),
            ("src/target.ts", "export const answer = 1;\n"),
        ],
        false,
    );
    let alias = "src/linked.ts";
    std::os::unix::fs::symlink("target.ts", root.path().join(alias)).expect("workspace link");
    let refs = answer(root.path(), &["refs", alias, "--json"], 0);
    assert_eq!(refs["value"]["target"]["file"], "src/target.ts");
    assert_eq!(incoming_edges(&refs), [("src/entry.test.ts", "import")]);
}

#[test]
fn graph_preserves_the_order_of_conditional_package_exports() {
    let root = workspace(
        &[
            ("src/entry.ts", "import { answer } from 'choice';\n"),
            (
                "packages/choice/package.json",
                r#"{"name":"choice","exports":{".":{"node":"./node.ts","import":"./import.ts"}}}"#,
            ),
            ("packages/choice/node.ts", "export const answer = 'node';\n"),
            (
                "packages/choice/import.ts",
                "export const answer = 'import';\n",
            ),
        ],
        false,
    );
    let modules = root.path().join("node_modules");
    std::fs::create_dir_all(&modules).expect("workspace module links");
    std::os::unix::fs::symlink("../packages/choice", modules.join("choice")).expect("workspace package link");
    let found = answer(root.path(), &["uses", "src/entry.ts", "--json"], 0);
    let edges = list(&found["value"]["moduleEdges"]);
    assert_eq!(edges.len(), 1);
    assert_eq!(edges[0]["to"], "packages/choice/node.ts");
}

#[test]
fn graph_does_not_read_resolver_config_outside_the_workspace() {
    let root = workspace(
        &[
            ("src/entry.ts", "import { answer } from '@outside';\n"),
            ("src/target.ts", "export const answer = 1;\n"),
        ],
        false,
    );
    std::fs::write(
        root.path().join("tsconfig.json"),
        r#"{"extends":"./outside.json"}"#,
    )
    .expect("refer to a configuration link");
    let outside = tempfile::tempdir().expect("outside folder");
    let config = outside.path().join("config.json");
    std::fs::write(
        config.as_path(),
        r#"{"compilerOptions":{"paths":{"@outside":["./src/target.ts"]}}}"#,
    )
    .expect("different configuration");
    std::os::unix::fs::symlink(&config, root.path().join("outside.json")).expect("configuration link");
    let found = answer(root.path(), &["uses", "src/entry.ts", "--json"], 2);
    assert_eq!(found["value"]["moduleEdges"], json!([]));
    let denied = list(&found["coverage"]["gaps"])
        .iter()
        .any(|gap| gap["kind"] == "unreadable_file" && gap["file"] == "outside.json");
    assert!(denied, "{found}");
}

#[test]
fn graph_reports_a_gap_for_invalid_configuration_bytes() {
    let root = workspace(
        &[
            ("src/entry.ts", "export { item } from './target';\n"),
            ("src/target.ts", "export const item = 1;\n"),
        ],
        false,
    );
    std::fs::write(root.path().join("tsconfig.json"), [0xff]).expect("invalid UTF-8 config");
    let result = answer(root.path(), &["uses", "src/entry.ts", "--json"], 2);
    assert_eq!(result["kind"], "incomplete");
    let gaps = list(&result["coverage"]["gaps"]);
    assert_eq!(gaps.len(), 1);
    assert_eq!(gaps[0]["kind"], "unreadable_file");
    assert_eq!(gaps[0]["file"], "tsconfig.json");
    let edges = list(&result["value"]["moduleEdges"]);
    assert_eq!(edges.len(), 1);
    assert_eq!(edges[0]["to"], "src/target.ts");
}
