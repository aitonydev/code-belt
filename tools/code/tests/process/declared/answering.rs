use super::super::workspace;
use crate::asking::workspace_root;
use crate::no_provider::ask_without_a_provider;
use serde_json::{Value, json};
use std::process::Command;

#[test]
fn rust_parse_gaps_and_describe_name_the_locked_grammar() {
    let metadata = Command::new("cargo")
        .args(["metadata", "--locked", "--offline", "--format-version", "1"])
        .current_dir(workspace_root())
        .output()
        .expect("ask Cargo for the locked package metadata");
    assert!(metadata.status.success(), "{metadata:?}");
    let metadata: Value = serde_json::from_slice(&metadata.stdout).expect("JSON metadata");
    let versions: Vec<_> = crate::asking::list(&metadata["packages"])
        .iter()
        .filter(|package| package["name"] == "tree-sitter-rust")
        .map(|package| crate::asking::text(&package["version"]))
        .collect();
    let [version] = versions.as_slice() else {
        panic!("expected one Rust grammar version, got {versions:?}");
    };
    let root = workspace(&[("src/lib.rs", "fn wanted(")], false);
    let describe = crate::asking::command()
        .args(["describe", "--json"])
        .current_dir(root.path())
        .output()
        .expect("run describe");
    assert!(describe.status.success(), "{describe:?}");
    let value: Value = serde_json::from_slice(&describe.stdout).expect("JSON");
    let program = json!({"name":"tree-sitter-rust","version":version});
    assert_eq!(
        value["evidence"]["matrix"][2]["sources"][0]["status"]["program"],
        program
    );
    let find = crate::asking::code(root.path(), &["find", "wanted", "--json"]);
    assert_eq!(find.status.code(), Some(2), "{find:?}");
    let answer: Value = serde_json::from_slice(&find.stdout).expect("JSON");
    assert_eq!(
        answer,
        json!({
            "kind": "incomplete",
            "value":{"kind":"names","found":[]},
            "coverage":{"population":1,"gaps":[{
                "kind":"unparsed_file","file":"src/lib.rs",
                "origin":{"source":"syntax","program":program}
            }]}
        })
    );
}

#[test]
fn find_distinguishes_a_proved_empty_result_from_an_unparsed_candidate() {
    let value = json!({"kind":"names","found":[]});
    let answered = json!({"kind":"answered","value":value,"coverage":{"population":1}});
    let incomplete = json!({
        "kind":"incomplete","value":value,"coverage":{"population":1,"gaps":[{
            "kind":"unparsed_file","file":"src/target.ts",
            "origin":{"source":"exact_syntax","program":{"name":"oxc","version":"0.165.1"}}
        }]}
    });
    for (source, code, wanted) in [
        ("// wanted\n", 0, answered),
        ("export function wanted(((\n", 2, incomplete),
    ] {
        let workspace = workspace(&[("src/target.ts", source)], false);
        let result = crate::asking::code(workspace.path(), &["find", "wanted", "--json"]);
        assert_eq!(result.status.code(), Some(code), "{result:?}");
        let actual: Value = serde_json::from_slice(&result.stdout).expect("JSON");
        assert_eq!(actual, wanted);
    }
}

#[test]
fn a_file_selector_refuses_a_rename_before_asking_a_provider() {
    let root = workspace(&[("target.ts", "export const value = 1;\n")], false);
    let target = json!({"kind":"file","file":"target.ts"});
    let request = json!({"target":target,"newName":"renamed","apply":false});
    let output = ask_without_a_provider(&["change", "rename"], &request, root.path());
    assert_eq!(output.status.code(), Some(3), "{output:?}");
    let actual: Value = serde_json::from_slice(&output.stdout).expect("JSON");
    assert_eq!(
        actual,
        json!({"kind":"refused","refusal":{"kind":"symbol_target_required"}})
    );
}

/// A file's module edges come from the module graph, so `refs` and `uses` answer with no language
/// provider on the path. `main.ts` really imports `target.ts`, so the edge is named by both
/// questions; an empty list here would prove nothing about the graph.
#[test]
fn refs_and_uses_of_a_file_answer_from_the_module_graph_without_a_provider() {
    let root = workspace(
        &[
            ("target.ts", "export const value = 1;\n"),
            (
                "main.ts",
                "import { value } from './target';\nexport const seen = value;\n",
            ),
        ],
        false,
    );
    let answer = |command: &str, file: &str| {
        let target = json!({"kind":"file","file":file});
        let output = ask_without_a_provider(&[command], &json!({"target":target}), root.path());
        assert_eq!(
            output.status.code(),
            Some(0),
            "{command} {file}: {output:?}"
        );
        serde_json::from_slice::<Value>(&output.stdout).expect("JSON")
    };
    for actual in [answer("refs", "target.ts"), answer("uses", "main.ts")] {
        assert_eq!(actual["kind"], "answered", "{actual}");
        let edges = actual["value"]["moduleEdges"]
            .as_array()
            .expect("module edges");
        assert_eq!(edges.len(), 1, "{actual}");
        assert_eq!(edges[0]["from"]["file"], "main.ts", "{actual}");
        assert_eq!(edges[0]["to"], "target.ts", "{actual}");
        assert_eq!(edges[0]["kind"], "import", "{actual}");
    }
}
