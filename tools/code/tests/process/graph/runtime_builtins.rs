//! Known runtime modules are external dependencies; unknown runtime names remain gaps.

use serde_json::json;

use crate::asking::list;
use crate::graph::answer;
use crate::keys::workspace;

fn runtime_import(specifier: &str) {
    let source = format!("import {{ test }} from '{specifier}';\ntest('entry', () => {{}});\n");
    let root = workspace(&[("src/entry.test.ts", &source)], false);
    let found = answer(root.path(), &["uses", "src/entry.test.ts", "--json"], 0);
    assert_eq!(found["kind"], "answered", "{found}");
    assert_eq!(found["value"]["moduleEdges"], json!([]), "{found}");
}

#[test]
fn a_node_test_builtin_is_external_to_the_workspace_graph() {
    runtime_import("node:test");
}

#[test]
fn a_bun_test_builtin_is_external_to_the_workspace_graph() {
    runtime_import("bun:test");
}

#[test]
fn the_other_bun_runtime_modules_are_external() {
    for specifier in ["bun", "bun:ffi", "bun:jsc", "bun:sqlite"] {
        let source = format!("import '{specifier}';\n");
        let root = workspace(&[("src/entry.ts", &source)], false);
        let found = answer(root.path(), &["uses", "src/entry.ts", "--json"], 0);
        assert_eq!(found["value"]["moduleEdges"], json!([]), "{found}");
    }
}

#[test]
fn an_unknown_bun_module_remains_an_unresolved_import() {
    let root = workspace(
        &[("src/entry.ts", "import 'bun:not-a-runtime-module';\n")],
        false,
    );
    let found = answer(root.path(), &["uses", "src/entry.ts", "--json"], 2);
    assert_eq!(found["kind"], "incomplete", "{found}");
    let gaps = list(&found["coverage"]["gaps"]);
    assert_eq!(gaps.len(), 1, "{found}");
    assert_eq!(gaps[0]["kind"], "unresolved_import");
    assert_eq!(gaps[0]["specifier"], "bun:not-a-runtime-module");
}
