use std::fs;

use serde_json::{Value, json};

use crate::asking::code;

const SOURCE: &str = "import { run as invoke } from \"@src/barrel\";\ninvoke(1);\nfunction local(invoke: (n: number) => number) { invoke(2); }\n";

fn fixture() -> tempfile::TempDir {
    let root = tempfile::tempdir().expect("workspace");
    let files = [
        (
            "tsconfig.json",
            r#"{"compilerOptions":{"module":"ESNext","moduleResolution":"Bundler","baseUrl":".","paths":{"@src/*":["./*"]}}}"#,
        ),
        ("api.ts", "export function run(n: number) { return n; }\n"),
        ("barrel.ts", "export { run } from './api';\n"),
        ("use.ts", SOURCE),
    ];
    for (file, contents) in files {
        fs::write(root.path().join(file), contents).expect("fixture file");
    }
    root
}

fn evidence(outcome: &std::process::Output) -> Value {
    serde_json::from_slice(&outcome.stdout).expect("JSON outcome")
}

#[test]
fn semantic_match_and_rewrite_follow_alias_and_barrel_but_exclude_the_local_binding() {
    let root = fixture();
    let args = [
        "--language",
        "typescript",
        "--pattern",
        "$CALL($ARG)",
        "--require-declaration",
        "CALL=api.ts",
        "--scope",
        "use.ts",
        "--json",
    ];
    let answer = crate::graph::answer(root.path(), &[["match"].as_slice(), &args].concat(), 0);
    assert_eq!(answer["value"]["searched"], json!(["use.ts"]));
    let hits = answer["value"]["matches"].as_array().expect("matches");
    assert_eq!(hits.len(), 1, "{answer}");
    let binding = hits[0]["captures"]
        .as_array()
        .expect("captures")
        .iter()
        .find(|capture| capture["name"] == "CALL")
        .expect("callee");
    assert_eq!(
        binding,
        &json!({
            "name":"CALL","text":"invoke","module":"api.ts",
            "span":{"file":"use.ts","start":{"line":2,"column":1},"end":{"line":2,"column":7}}
        })
    );
    let preview = ["change", "rewrite", "--replacement", "$CALL(4)"];
    let answer = crate::graph::answer(root.path(), &[preview.as_slice(), &args].concat(), 0);
    assert_eq!(
        answer["value"]["plan"]["edits"],
        json!([{
            "span":{"file":"use.ts","start":{"line":2,"column":1},"end":{"line":2,"column":10}},
            "newText":"invoke(4)"
        }])
    );
    let output = code(
        root.path(),
        &[preview.as_slice(), &args, &["--apply"]].concat(),
    );
    let answer = evidence(&output);
    assert_eq!(output.status.code(), Some(3), "{answer}");
    assert_eq!(answer["refusal"]["why"]["kind"], "unsupported_writer");
    assert_eq!(
        fs::read_to_string(root.path().join("use.ts")).expect("source"),
        SOURCE
    );
}

#[test]
fn an_import_requirement_preserves_the_import_spelling() {
    let root = fixture();
    fs::write(
        root.path().join("use.ts"),
        "import { run } from './barrel';\nrun(1);\n",
    )
    .expect("relative import");
    let output = code(
        root.path(),
        &[
            "match",
            "--language",
            "typescript",
            "--pattern",
            "$CALL($ARG)",
            "--require",
            "CALL=./barrel",
            "--scope",
            "use.ts",
            "--json",
        ],
    );
    let answer = evidence(&output);
    assert_eq!(output.status.code(), Some(0), "{answer}");
    let hits = answer["value"]["matches"].as_array().expect("matches");
    assert_eq!(hits.len(), 1, "{answer}");
    assert!(
        hits[0]["captures"]
            .as_array()
            .expect("captures")
            .iter()
            .any(|capture| capture["name"] == "CALL" && capture["module"] == "./barrel")
    );
}

#[test]
fn semantic_match_names_unresolved_and_malformed_inputs() {
    let root = fixture();
    fs::write(
        root.path().join("use.ts"),
        "import { run as invoke } from '@src/missing';\ninvoke(1);\n",
    )
    .expect("unresolved consumer");
    let args = [
        "match",
        "--language",
        "typescript",
        "--pattern",
        "$CALL($ARG)",
        "--require-declaration",
        "CALL=api.ts",
        "--scope",
        "use.ts",
        "--json",
    ];
    let output = code(root.path(), &args);
    let answer = evidence(&output);
    assert_eq!(output.status.code(), Some(2), "{answer}");
    assert_eq!(answer["value"]["matches"], json!([]));
    assert_eq!(answer["coverage"]["gaps"][0]["kind"], "no_verdict");
    assert_eq!(
        answer["coverage"]["gaps"][0]["at"],
        json!([{"line":2,"column":1}])
    );

    fs::write(root.path().join("use.ts"), "function broken( {\n").expect("malformed consumer");
    let output = code(root.path(), &args);
    let answer = evidence(&output);
    assert_eq!(output.status.code(), Some(2), "{answer}");
    assert_eq!(answer["coverage"]["gaps"][0]["kind"], "unparsed_file");
    assert_eq!(answer["coverage"]["gaps"][0]["file"], "use.ts");
}
