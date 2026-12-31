//! A retained debugger run reaches each public runtime probe entry point.

use std::fs;
use std::io::Write;
use std::os::unix::fs::symlink;
use std::path::Path;
use std::process::Stdio;

use serde_json::{Value, json};

use crate::asking::{code, command};
use crate::graph::answer;
use crate::serve::support::Server;

#[test]
fn retained_runtime_probe_agrees_across_cli_request_and_mcp() {
    let root = tempfile::tempdir().expect("an owned folder");
    write_pair(root.path());
    let words = [
        "probe-runtime",
        "capture.json",
        "after",
        "--source-root",
        "/captured",
        "--against-run",
        "before",
        "--watch",
        "selected",
        "--json",
    ];
    let truth = answer(root.path(), &words, 2);
    assert_eq!(
        truth["value"]["current"]["sites"][0]["observation"]["kind"],
        "hit"
    );
    assert_eq!(
        truth["value"]["comparisons"][0]["locals"],
        json!(["different_display"])
    );
    assert!(!truth.to_string().contains("PRIVATE_"));

    let request = json!({
        "current":{"capture":"capture.json", "run":"after", "sourceRoot":"/captured"},
        "baseline":{"capture":"capture.json", "run":"before"},
        "watch":["selected"]
    });
    assert_eq!(request_through_stdin(root.path(), &request), truth);

    let mut typed_server = Server::start(root.path(), &[]);
    assert_eq!(typed_server.ask("probe-runtime", &request)["result"], truth);
    let typed_tool = typed_server.ask(
        "tools/call",
        &json!({"name":"probe-runtime", "arguments":request}),
    );
    assert_eq!(typed_tool["result"]["structuredContent"], truth);

    let mut server = Server::spoken(root.path(), &[]);
    let (_, text_words) = words.split_last().expect("the last option selects JSON");
    let expected = code(root.path(), text_words);
    let mcp = server.ask(
        "tools/call",
        &json!({"name":"code-belt","arguments":{"args":text_words}}),
    );
    let reply = mcp["result"]["content"][0]["text"]
        .as_str()
        .expect("MCP answers in text");
    let stdout = String::from_utf8(expected.stdout).expect("the normal CLI's text");
    assert_eq!(stdout.strip_suffix('\n'), Some(reply));
    assert!(reply.starts_with("Incomplete runtime evidence\n"));
    assert_eq!(mcp["result"]["isError"], false);
}

fn write_pair(root: &Path) {
    let at = "/captured/score.rs";
    let capture = |value| {
        json!({
            "set_breakpoint": {"success":true, "verified":false, "line":7, "file":at},
            "start_debugging": {"success":true, "state":"paused", "data":{"reason":"breakpoint"},
                "location":{"file":at, "line":7}, "snapshot":{"frames":[{"file":at, "line":7}],
                    "locals":{"selected":value}}},
            "get_local_variables": {"success":true, "frame":{"file":at, "line":7}, "variables":[
                {"name":"selected", "value":value, "variablesReference":0, "expandable":false}
            ]},
            "evaluate_expression": {"success":true, "result":"PRIVATE_IGNORED"}
        })
    };
    fs::write(
        root.join("capture.json"),
        json!({"before":capture("PRIVATE_BEFORE"),"after":capture("PRIVATE_AFTER")}).to_string(),
    )
    .expect("write retained test replies");
}

fn request_through_stdin(root: &Path, request: &Value) -> Value {
    let mut child = command()
        .args(["probe-runtime", "--request", "-", "--json", "--workspace"])
        .arg(root)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("a request runner");
    writeln!(child.stdin.take().expect("input"), "{request}").expect("send the request");
    let typed = child.wait_with_output().expect("a process outcome");
    assert_eq!(typed.status.code(), Some(2));
    serde_json::from_slice(&typed.stdout).expect("a request outcome")
}

#[test]
fn retained_runtime_probe_refuses_oversized_and_outside_workspace_input() {
    let outside = tempfile::tempdir().expect("an outside folder");
    let workspace = tempfile::tempdir().expect("an owned folder");
    let external = outside.path().join("secret.json");
    fs::write(&external, "PRIVATE_CAPTURE_CANARY").expect("an outside file");
    symlink(external, workspace.path().join("escape.json")).expect("outside link");
    let oversized = workspace.path().join("large.json");
    fs::File::create(oversized)
        .expect("an owned file")
        .set_len(1024 * 1024 + 1)
        .expect("over the cap");
    for (name, kind) in [
        ("escape.json", "capture_not_read"),
        ("large.json", "capture_too_large"),
    ] {
        let cli = code(
            workspace.path(),
            &["probe-runtime", name, "selected", "--json"],
        );
        let result: Value = serde_json::from_slice(&cli.stdout).expect("a refusal outcome");
        assert_eq!(cli.status.code(), Some(3));
        assert_eq!(
            result,
            json!({"kind":"refused","refusal":{"kind":kind,"run":"current"}})
        );
    }
}
