//! The pinned second method for transitive reach, driven through the built executable.

use std::path::Path;

use serde_json::{Value, json};

use crate::graph::answer;
use crate::keys::workspace;
use crate::pinned::pinned_fallow_version;
use crate::reach_reads::reached_at_depth;

fn project() -> tempfile::TempDir {
    workspace(
        &[
            (
                "package.json",
                r#"{"name":"reach-test","private":true,"main":"src/main.ts"}"#,
            ),
            ("src/seed.ts", "export const seed = 1;"),
            ("src/bridge.ts", "export { seed } from './seed';"),
            (
                "src/main.ts",
                "import { seed } from './bridge'; console.log(seed);",
            ),
            ("src/orphan.ts", "export const orphan = 2;"),
        ],
        true,
    )
}

#[test]
fn both_methods_reach_a_transitive_consumer_and_neither_reaches_its_neighbor() {
    let root = project();
    let result = answer(
        root.path(),
        &["reach", "--file", "src/seed.ts", "--json"],
        0,
    );
    assert_eq!(
        reached_at_depth(&result),
        [("src/bridge.ts", 1), ("src/main.ts", 2)]
    );
    let empty = answer(
        root.path(),
        &["reach", "--file", "src/orphan.ts", "--json"],
        0,
    );
    assert_eq!(reached_at_depth(&empty), []);
    assert!(!root.path().join(".fallow").exists());
}

#[test]
fn disagreement_preserves_the_native_path_and_names_both_evidence_sources() {
    let root = project();
    std::fs::write(
        root.path().join(".fallowrc.json"),
        r#"{"ignorePatterns":["src/main.ts"]}"#,
    )
    .expect("exclude the consumer from just one method");
    assert_incomplete_path(
        root.path(),
        &json!({
            "kind":"sources_disagree",
            "file":"src/main.ts",
            "at":[],
            "first":{"source":"module_graph","program":{"name":"oxc_resolver","version":"11.25.1"}},
            "second":{"source":"convention_source","program":{"name":"fallow","version":pinned_fallow_version()}}
        }),
    );
}

#[test]
fn missing_packages_make_the_second_method_incomplete_but_do_not_erase_the_native_path() {
    let root = project();
    let declares = r#"{"name":"reach-test","private":true,"main":"src/main.ts","dependencies":{"left-pad":"1.0.0"}}"#;
    std::fs::write(root.path().join("package.json"), declares).expect("a declared package");
    std::fs::remove_dir(root.path().join("node_modules")).expect("packages are absent");
    assert_incomplete_path(
        root.path(),
        &json!({
            "kind":"evidence_source_unavailable",
            "source":"convention_source",
            "program":"node_modules",
            "install":"npm install"
        }),
    );
    let direct = answer(
        root.path(),
        &[
            "reach",
            "--file",
            "src/seed.ts",
            "--depth",
            "direct",
            "--json",
        ],
        2,
    );
    assert_eq!(reached_at_depth(&direct), [("src/bridge.ts", 1)]);
}

fn assert_incomplete_path(root: &Path, gap: &Value) {
    let result = answer(root, &["reach", "--file", "src/seed.ts", "--json"], 2);
    assert_eq!(
        reached_at_depth(&result),
        [("src/bridge.ts", 1), ("src/main.ts", 2)]
    );
    assert_eq!(result["coverage"]["gaps"], json!([gap]));
}
