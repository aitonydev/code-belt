//! The expectation is request data, so typed stdin and CLI options have one meaning.

use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

use serde_json::{Value, json};

use crate::asking::binary;

use super::{expecting, finding};

fn requested(root: &Path, name: &str, expected_exit: i32) -> Value {
    let mut child = crate::asking::command()
        .args(["find", "--request", "-", "--json", "--workspace"])
        .arg(root)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("start the typed request");
    let request = json!({"kind":"name","name":[name],"expect":"none"});
    child
        .stdin
        .take()
        .expect("piped stdin")
        .write_all(&serde_json::to_vec(&request).expect("a typed request"))
        .expect("send the request");
    let output = child.wait_with_output().expect("Code Belt settles");
    assert_eq!(output.status.code(), Some(expected_exit), "{output:?}");
    serde_json::from_slice(&output.stdout).expect("one JSON outcome")
}

#[test]
fn a_typed_empty_expectation_meets_none_like_the_cli_flag() {
    let root = finding();
    let typed = requested(root.path(), "missing", 0);
    let options = expecting(root.path(), &["find", "missing"], 0);
    assert_eq!(typed, options);
    assert_eq!(typed["value"]["found"], json!([]));
    assert_eq!(typed["coverage"]["population"], 1);
}

#[test]
fn a_typed_unmet_expectation_keeps_the_same_nonempty_answer() {
    let root = finding();
    let typed = requested(root.path(), "needle", 1);
    let options = expecting(root.path(), &["find", "needle"], 1);
    assert_eq!(typed, options);
    assert_eq!(typed["value"]["found"][0]["name"], json!(["needle"]));
}

#[test]
fn served_expectations_preserve_empty_and_nonempty_outcomes_by_both_methods() {
    let root = finding();
    let mut server = crate::serve::support::Server::start(root.path(), &[]);
    for (name, exit) in [("missing", 0), ("needle", 1)] {
        let expected = expecting(root.path(), &["find", name], exit);
        let request = json!({"kind":"name","name":[name],"expect":"none"});
        assert_eq!(server.ask("find", &request)["result"], expected);
        let called = server.ask("tools/call", &json!({"name":"find","arguments":request}));
        assert_eq!(called["result"]["structuredContent"], expected);
        assert_eq!(called["result"]["isError"], false);
    }
}

#[test]
fn the_generated_sdk_keeps_the_full_answer_on_an_unmet_expectation() {
    let root = finding();
    let output = Command::new("bun")
        .args(["--eval", SDK_CHECK])
        .env(
            "CODE_BELT_TEST_SDK",
            crate::asking::workspace_root().join("sdk"),
        )
        .env("CODE_BELT_TEST_BINARY", binary())
        .env("CODE_BELT_TEST_WORKSPACE", root.path())
        // A kept session would start a keeper in the user's own runtime folder.
        .env("CODE_BELT_SESSIONS", "call")
        .output()
        .expect("the generated SDK runs the real host");
    assert!(output.status.success(), "{output:?}");
    let replies: Vec<Value> = serde_json::from_slice(&output.stdout).expect("both SDK replies");
    assert_eq!(
        replies,
        vec![
            expecting(root.path(), &["find", "missing"], 0),
            expecting(root.path(), &["find", "needle"], 1)
        ]
    );
}

const SDK_CHECK: &str = r#"
const { codeBelt } = await import(`${process.env.CODE_BELT_TEST_SDK}/generated/code/index.ts`);
const { spawnClient } = await import(`${process.env.CODE_BELT_TEST_SDK}/src/transport/spawn.ts`);
const { find } = spawnClient(codeBelt);
const options = { binary: process.env.CODE_BELT_TEST_BINARY, cwd: process.env.CODE_BELT_TEST_WORKSPACE };
const replies = [];
for (const name of ["missing", "needle"]) {
  replies.push(await find({ kind: "name", name: [name], expect: "none" }, options));
}
console.log(JSON.stringify(replies));
"#;
