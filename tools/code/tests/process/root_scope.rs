use std::collections::BTreeSet;
use std::io::Write;
use std::process::Stdio;

use serde_json::{Value, json};

use crate::asking::path_with_tsrs;

fn workspace() -> tempfile::TempDir {
    let root = crate::keys::workspace(
        &[
            ("src/a.ts", "export const a = JSON.parse('{}');\n"),
            ("outside/b.ts", "export const b = JSON.parse('{}');\n"),
        ],
        false,
    );
    std::fs::write(root.path().join("tsconfig.json"), r#"{"compilerOptions":{"strict":true,"noEmit":true,"module":"esnext","moduleResolution":"bundler"},"include":["**/*.ts"]}"#).expect("project options");
    root
}

fn requested(root: &std::path::Path, operation: &str, request: &Value) -> Value {
    let mut child = crate::asking::command()
        .args([operation, "--request", "-", "--json", "--workspace"])
        .arg(root)
        .env("PATH", path_with_tsrs())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("Code Belt process");
    writeln!(child.stdin.take().expect("input"), "{request}").expect("request");
    let output = child.wait_with_output().expect("Code Belt reply");
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    serde_json::from_slice(&output.stdout).expect("outcome")
}

#[test]
fn unused_root_cli_and_requests_examine_both_folders() {
    let root = workspace();
    let expected = requested(root.path(), "unused", &json!({}));
    assert_eq!(expected["coverage"]["population"], 2);
    let names: BTreeSet<_> = expected["value"]["unused"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["name"][0].as_str().unwrap())
        .collect();
    assert_eq!(names, BTreeSet::from(["a", "b"]));
    assert_eq!(
        requested(root.path(), "unused", &json!({"scope":null})),
        expected
    );
    for args in [vec!["unused", "--json"], vec!["unused", ".", "--json"]] {
        assert_eq!(crate::graph::answer(root.path(), &args, 0), expected);
    }
}

#[test]
fn probe_root_cli_and_requests_examine_both_folders() {
    let root = workspace();
    let expected = requested(root.path(), "probe", &json!({"name":"type-safety"}));
    assert_eq!(
        expected["value"]["examined"],
        json!(["outside/b.ts", "src/a.ts"])
    );
    assert_eq!(expected["value"]["sites"].as_array().unwrap().len(), 2);
    assert_eq!(
        requested(
            root.path(),
            "probe",
            &json!({"name":"type-safety","scope":null})
        ),
        expected
    );
    for args in [
        vec!["probe", "type-safety", "--json"],
        vec!["probe", "type-safety", "--scope", ".", "--json"],
    ] {
        assert_eq!(crate::graph::answer(root.path(), &args, 0), expected);
    }
}
