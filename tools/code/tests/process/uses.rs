//! Callees are checked against the construct fixture's independent key, by declaration.

use std::collections::BTreeSet;

use serde_json::Value;

use crate::asking::{code, list, place, text, workspace_root};
use crate::keys::{key_names, make_fixture, workspace_names};

/// The calls and constructors of an answer of `uses`, in the form of the keys: each place with
/// its spelling, usage, the workspace symbols that it names, its alias and whether it is external.
pub(crate) fn calls(outcome: &Value) -> Vec<Value> {
    list(&outcome["value"]["uses"]).iter()
        .filter(|item| matches!(item["reference"]["usage"].as_str(), Some("call" | "construct")))
        .map(|item| {
            let targets = list(&item["targets"]);
            let symbols: Vec<&Value> = targets.iter().filter(|target| target["kind"] == "workspace").map(|target| &target["symbol"]).collect();
            let names: BTreeSet<String> = symbols.iter().map(|symbol| list(&symbol["name"]).iter().map(text).collect::<Vec<_>>().join(".")).collect();
            let declarations: BTreeSet<String> = symbols.iter().flat_map(|symbol| list(&symbol["declarations"])).map(|declaration| place(&declaration["span"])).collect();
            serde_json::json!({"at": place(&item["reference"]["span"]), "spelling": item["spelling"], "usage": item["reference"]["usage"], "names": names, "declarations": declarations, "alias": item["reference"]["alias"], "external": targets.iter().any(|target| target["kind"] == "external")})
        }).collect()
}

fn callees(name: &str) {
    let root = make_fixture("typescript");
    let key: Value = serde_json::from_slice(
        &std::fs::read(workspace_root().join("tools/code/tests/fixtures/typescript/key.json")).expect("the construct key"),
    )
    .expect("the key is JSON");
    let expected = &key["callees"][name];
    let target = format!("{}#{name}", text(&expected["file"]));
    let output = code(root.path(), &["uses", &target, "--json"]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let outcome: Value = serde_json::from_slice(&output.stdout).expect("one outcome");
    assert_eq!(outcome["kind"], "answered");
    let calls = calls(&outcome);
    let sites: Value =
        serde_json::from_str(include_str!("../fixtures/uses-key.json")).expect("the independently checked uses key");
    assert_eq!(
        serde_json::json!(calls),
        sites[name],
        "{name}: exact call places and targets"
    );
    let by_usage = |usage: &str| -> BTreeSet<String> {
        workspace_names(
            list(&outcome["value"]["uses"])
                .iter()
                .filter(|item| item["reference"]["usage"] == usage),
        )
    };
    assert_eq!(
        by_usage("call"),
        key_names(expected, "user"),
        "{name}: callees"
    );
    assert_eq!(
        by_usage("construct"),
        key_names(expected, "constructors"),
        "{name}: constructors"
    );
}

#[test]
fn the_pipeline_callees_match_the_construct_key() {
    callees("runPipeline");
}

#[test]
fn an_import_alias_resolves_to_the_callee_declaration() {
    callees("welcome");
}

#[test]
fn methods_and_constructors_match_the_construct_key() {
    callees("chorus");
}

#[test]
fn a_usage_filter_restricts_the_population_before_resolving_it() {
    let root = make_fixture("typescript");
    let output = code(
        root.path(),
        &[
            "uses",
            "packages/core/src/pipeline.ts#runPipeline",
            "--usage",
            "call",
            "--json",
        ],
    );
    assert_eq!(output.status.code(), Some(0));
    let value: Value = serde_json::from_slice(&output.stdout).expect("one outcome");
    assert_eq!(value["coverage"]["population"], 5);
    assert_eq!(list(&value["value"]["uses"]).len(), 5);
    assert_eq!(value["value"]["notReferences"], serde_json::json!([]));
    assert!(
        list(&value["value"]["uses"])
            .iter()
            .all(|item| item["reference"]["usage"] == "call")
    );
}

#[test]
fn an_unknown_usage_is_rejected_by_the_grammar() {
    let root = make_fixture("typescript");
    let output = code(
        root.path(),
        &[
            "uses",
            "packages/core/src/pipeline.ts#runPipeline",
            "--usage",
            "not-a-usage",
            "--json",
        ],
    );
    assert_eq!(output.status.code(), Some(64));
}

#[test]
fn an_unnamed_native_callee_is_a_target_without_a_fabricated_symbol() {
    let root = tempfile::tempdir().expect("workspace");
    for (file, text) in [
        (
            "tsconfig.json",
            r#"{"compilerOptions":{"module":"esnext","moduleResolution":"bundler","target":"es2022","strict":true}}"#,
        ),
        ("callee.ts", "export default () => 42;\n"),
        (
            "use.ts",
            "import run from './callee';\nexport function caller() { return run(); }\n",
        ),
    ] {
        std::fs::write(root.path().join(file), text).expect("source");
    }
    let output = code(
        root.path(),
        &["uses", "use.ts#caller", "--usage", "call", "--json"],
    );
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let outcome: Value = serde_json::from_slice(&output.stdout).expect("outcome");
    let outgoing = list(&outcome["value"]["uses"]);
    assert_eq!(outgoing.len(), 1);
    assert_eq!(
        outgoing[0]["targets"],
        serde_json::json!([{
            "kind": "workspace_target", "range": {
                "file": "callee.ts", "start": {"line": 1, "column": 1},
                "end": {"line": 1, "column": 25}
            }
        }, {
            "kind": "workspace_target", "range": {
                "file": "callee.ts", "start": {"line": 1, "column": 16},
                "end": {"line": 1, "column": 24}
            }
        }])
    );
    let output = code(
        root.path(),
        &[
            "uses",
            "use.ts#caller",
            "--usage",
            "call",
            "--depth",
            "2",
            "--json",
        ],
    );
    assert_eq!(
        output.status.code(),
        Some(2),
        "a range alone is not a chain selector: {output:?}"
    );
    let outcome: Value = serde_json::from_slice(&output.stdout).expect("outcome");
    assert_eq!(list(&outcome["value"]["uses"]).len(), 1);
    assert_eq!(outcome["coverage"]["gaps"][0]["kind"], "no_verdict");
}
