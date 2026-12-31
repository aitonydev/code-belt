//! `match` on the three surfaces that call it from outside: the command line with `--request -`
//! and its options, and `code-belt serve` through a `tools/call` of the MCP. Each answer is compared
//! with the expected lines, which are written from the source file of the workspace.

use std::io::Write;
use std::process::Stdio;

use serde_json::{Value, json};

use super::serve::support::Server;
use crate::asking::code;

#[path = "match_semantic.rs"]
mod semantic;

/// A workspace with one Rust file that calls `Some` twice.
fn workspace() -> tempfile::TempDir {
    let root = tempfile::tempdir().expect("a temporary folder");
    std::fs::create_dir_all(root.path().join("src")).expect("the source folder");
    std::fs::write(
        root.path().join("src/main.rs"),
        "fn run() {\n    let v = Some(1);\n    let w = Some(v);\n}\n",
    )
    .expect("the source file");
    root
}

/// The request of `Some($VALUE)` in the folder `src`, in the wire form of the contract.
fn request() -> Value {
    json!({ "pattern": { "language": "rust", "text": "Some($VALUE)" }, "scope": "src" })
}

/// The lines that an answer of `match` names, in document order.
fn lines(outcome: &Value) -> Vec<String> {
    outcome["value"]["matches"]
        .as_array()
        .expect("the matches of the answer")
        .iter()
        .map(|found| found["line"].as_str().expect("a line").to_owned())
        .collect()
}

#[test]
fn match_through_request_on_stdin_and_through_its_options_give_the_same_answer() {
    let root = workspace();
    let mut child = crate::asking::command()
        .args(["match", "--request", "-", "--json", "--workspace"])
        .arg(root.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("run code-belt match");
    let mut input = child.stdin.take().expect("the input is open");
    writeln!(input, "{}", request()).expect("write the request");
    drop(input);
    let output = child.wait_with_output().expect("code-belt match ends");
    let by_request: Value = serde_json::from_slice(&output.stdout).expect("the outcome is JSON");

    let by_options = code(
        root.path(),
        &[
            "match",
            "--language",
            "rust",
            "--pattern",
            "Some($VALUE)",
            "--scope",
            "src",
            "--json",
        ],
    );
    let by_options: Value = serde_json::from_slice(&by_options.stdout).expect("the outcome is JSON");

    assert_eq!(by_request["kind"], "answered", "{by_request}");
    assert_eq!(
        lines(&by_request),
        ["    let v = Some(1);", "    let w = Some(v);"]
    );
    assert_eq!(by_request, by_options);
}

/// `code-belt serve` answers `match` as a tool. The server is the one that the serve tests start.
#[test]
fn the_mcp_server_lists_match_and_answers_a_tools_call_with_the_command_line_outcome() {
    let root = workspace();
    let mut server = Server::start(root.path(), &[]);

    let listed = server.ask("tools/list", &json!({}));
    let names: Vec<&str> = listed["result"]["tools"]
        .as_array()
        .expect("the tools of the server")
        .iter()
        .filter_map(|tool| tool["name"].as_str())
        .collect();
    assert!(names.contains(&"match"), "{names:?}");

    let called = server.ask(
        "tools/call",
        &json!({ "name": "match", "arguments": request() }),
    );
    let structured = &called["result"]["structuredContent"];
    assert_eq!(structured["kind"], "answered", "{called}");
    assert_eq!(
        lines(structured),
        ["    let v = Some(1);", "    let w = Some(v);"]
    );
}

#[test]
fn a_pattern_that_does_not_parse_is_refused_by_the_command_line() {
    let root = workspace();
    let output = code(
        root.path(),
        &[
            "match",
            "--language",
            "rust",
            "--pattern",
            "Some($VALUE",
            "--scope",
            "src",
            "--json",
        ],
    );

    assert_eq!(output.status.code(), Some(3), "{output:?}");
    let answer: Value = serde_json::from_slice(&output.stdout).expect("the refusal is JSON");
    assert_eq!(answer["kind"], "refused", "{answer}");
    assert!(answer.to_string().contains("invalid_pattern"), "{answer}");
}

#[test]
fn match_text_prints_each_capture_and_the_module_it_resolved() {
    let root = workspace();
    std::fs::write(
        root.path().join("src/main.rs"),
        "use crate::store::save;\nfn run() { save(1); }\n",
    )
    .expect("the source file");

    let output = code(
        root.path(),
        &[
            "match",
            "--language",
            "rust",
            "--pattern",
            "$FUNC($ARG)",
            "--require",
            "FUNC=crate::store",
            "--scope",
            "src",
        ],
    );

    assert!(output.status.success(), "{output:?}");
    let text = String::from_utf8(output.stdout).expect("text output");
    assert_eq!(
        text.trim_end_matches('\n'),
        "matches: 1 in 1 searched files\nsrc/main.rs:2:12: fn run() { save(1); }\n  $FUNC = save from crate::store\n  $ARG = 1"
    );
}
