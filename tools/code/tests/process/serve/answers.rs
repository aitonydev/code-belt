//! The answers of `code-belt serve`: one question through three surfaces, the server that keeps its
//! session, and each operation with the same answer as the command line.

use std::io::Write;
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use serde_json::{Value, json};

use super::support::{Server, greet_request, running_below, still_running, two_files};
use crate::asking::{assert_pinned_tsrs, code, path_with_tsrs};

#[test]
fn name_search_reads_mixed_languages_and_refreshes_the_inventory() {
    let root = two_files();
    let write = |path: &str, content: &str| std::fs::write(root.path().join(path), content).unwrap();
    write(".gitignore", "ignored.*\n");
    write("ignored.yaml", "greet: 1\n");
    write("ignored.ts", "export function greet() {}\n");
    write("a.json", r#"{"greet":1}"#);
    write("b.py", "def greet(): pass\n");
    write("c.kt", "fun greet() {}\n");
    let mut server = Server::start(root.path(), &[]);
    let mut find = || server.ask("find", &json!({"kind":"name","name":["greet"]}))["result"].take();
    let answer = find();
    assert_eq!(answer["kind"], "incomplete");
    assert_eq!(answer["coverage"]["gaps"][0]["file"], "c.kt");
    let files = |answer: &Value| {
        answer["value"]["found"]
            .as_array()
            .unwrap()
            .iter()
            .map(|entry| entry["declaration"]["span"]["file"].clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(files(&answer), ["a.json", "b.py", "src/greet.ts"]);
    std::fs::remove_file(root.path().join("a.json")).unwrap();
    write("d.yml", "greet: 1\n");
    assert_eq!(files(&find()), ["b.py", "d.yml", "src/greet.ts"]);
}

#[test]
fn repeated_find_keeps_name_specific_gaps_in_partially_read_documents() {
    let root = two_files();
    let doc = root.path().join("README.md");
    std::fs::write(&doc, "# First Steps\n\n```unread\nnpm create Alpha\n```\n").expect("a fenced command");
    let mut server = Server::start(root.path(), &[]);
    let mut find = |name: &str| server.ask("find", &json!({"kind":"name","name":[name]}))["result"].take();
    assert_eq!(find("Absent")["kind"], "answered");
    assert_eq!(find("Other")["kind"], "answered");
    assert_eq!(
        find("first-steps")["value"]["found"][0]["name"],
        json!(["first-steps"])
    );
    let partial = find("alpha");
    assert_eq!(partial["kind"], "incomplete");
    assert_eq!(partial["coverage"]["gaps"][0]["file"], "README.md");
    assert_eq!(partial["coverage"]["gaps"][0]["at"][0]["line"], 4);
    std::fs::write(doc, "# First Steps\n\n```unread\nnpm create Bravo\n```\n").expect("same length edit");
    assert_eq!(find("alpha")["kind"], "answered");
    assert_eq!(find("Bravo")["kind"], "incomplete");
}

#[test]
fn repeated_find_reads_shell_declarations_but_not_command_arguments() {
    let root = two_files();
    let doc = root.path().join("README.md");
    let write = |name| std::fs::write(&doc, format!("```bash\nnpm create Alpha\n{name}=1\n```\n")).unwrap();
    write("Bravo");
    let mut server = Server::start(root.path(), &[]);
    let mut find = |name: &str| server.ask("find", &json!({"kind":"name","name":[name]}))["result"].take();
    let command = find("Alpha");
    assert_eq!(command["kind"], "answered");
    assert_eq!(command["value"]["found"], json!([]));
    assert_eq!(find("Bravo")["value"]["found"][0]["name"], json!(["Bravo"]));
    write("Delta");
    assert_eq!(find("Bravo")["value"]["found"], json!([]));
    assert_eq!(find("Delta")["value"]["found"][0]["name"], json!(["Delta"]));
}

#[test]
fn repeated_find_sees_decoded_keys_edits_and_gaps_in_the_current_bytes() {
    let root = two_files();
    let yaml = root.path().join("config.yml");
    std::fs::write(&yaml, "\"\\u0041lpha\": 1\n").expect("escaped key");
    let mut server = Server::start(root.path(), &[]);
    let mut find = |name: &str| server.ask("find", &json!({"kind":"name","name":[name]}))["result"].take();
    assert_eq!(find("Bravo")["value"]["found"], json!([]));
    assert_eq!(find("Alpha")["value"]["found"][0]["name"], json!(["Alpha"]));
    std::fs::write(&yaml, "\"\\u0042ravo\": 1\n").expect("same length edit");
    assert_eq!(find("Alpha")["value"]["found"], json!([]));
    assert_eq!(find("Bravo")["value"]["found"][0]["name"], json!(["Bravo"]));
    std::fs::write(&yaml, "bravo: [\n").expect("malformed input");
    assert_eq!(find("Bravo")["kind"], "incomplete");
    std::fs::remove_file(yaml).expect("withdrawal");
    assert_eq!(find("Bravo")["kind"], "answered");
    std::fs::write(root.path().join("bad.json"), r#"{"a":1,"a":2}"#).expect("duplicate keys");
    for name in ["Alpha", "Bravo"] {
        assert_eq!(find(name)["kind"], "incomplete");
    }
}

#[test]
fn native_rule_files_agree_across_cli_rpc_and_mcp_and_keep_the_write_opt_in() {
    let root = crate::keys::workspace(&[("src/a.ts", "foo(1);\n")], false);
    std::fs::write(
        root.path().join("rules.yml"),
        "language: TypeScript\nrule: {pattern: foo($X)}\nfix: bar($X)\n",
    )
    .expect("a native rule file");
    let cli = code(
        root.path(),
        &["change", "rewrite-file", "rules.yml", "--json"],
    );
    assert_eq!(cli.status.code(), Some(0), "{cli:?}");
    let expected: Value = serde_json::from_slice(&cli.stdout).expect("a CLI outcome");
    let request = json!({"file": "rules.yml"});
    let call = json!({"name": "change-rewrite-file", "arguments": request});
    let mut denied = Server::start(root.path(), &[]);
    assert_eq!(denied.ask("tools/call", &call)["error"]["code"], -32601);
    drop(denied);
    let mut allowed = Server::start(root.path(), &["--allow-changes"]);
    assert_eq!(
        allowed.ask("change-rewrite-file", &request)["result"],
        expected
    );
    let mcp = allowed.ask("tools/call", &call);
    assert_eq!(mcp["result"]["structuredContent"], expected);
    assert_eq!(mcp["result"]["isError"], false);
    assert_eq!(
        std::fs::read_to_string(root.path().join("src/a.ts")).expect("unchanged source"),
        "foo(1);\n"
    );
}

#[test]
fn one_question_through_the_command_line_the_plain_method_and_tools_call_gives_one_outcome() {
    assert_pinned_tsrs();
    let root = two_files();
    let command_line = code(root.path(), &["refs", "src/greet.ts#greet", "--json"]);
    assert_eq!(command_line.status.code(), Some(0), "{command_line:?}");
    let from_the_command_line: Value = serde_json::from_slice(&command_line.stdout).expect("the outcome is JSON");
    // The hand-counted answer: one reference, the call on line 3; the import names it too.
    assert_eq!(
        from_the_command_line["kind"], "answered",
        "{from_the_command_line}"
    );
    assert_eq!(
        from_the_command_line["value"]["references"]
            .as_array()
            .expect("references")
            .len(),
        2
    );

    let mut server = Server::start(root.path(), &[]);
    let plain = server.ask("refs", &greet_request());
    let called = server.ask(
        "tools/call",
        &json!({ "name": "refs", "arguments": greet_request() }),
    );
    assert_eq!(plain["result"], from_the_command_line);
    assert_eq!(called["result"]["structuredContent"], from_the_command_line);
    assert_eq!(called["result"]["isError"], false);
}

#[test]
fn code_serve_keeps_one_server_for_its_caller_and_ends_it_with_the_input() {
    assert_pinned_tsrs();
    for (method, request) in [
        ("refs", greet_request()),
        ("unused", json!({"scope":"src"})),
    ] {
        let root = two_files();
        let mut server = Server::start(root.path(), &[]);
        let first = server.ask(method, &request);
        let after_one = running_below(server.child.id());
        let second = server.ask(method, &request);
        let after_two = running_below(server.child.id());
        println!(
            "code-belt serve {}: servers after one question {after_one:?}, after two {after_two:?}",
            server.child.id()
        );
        assert_eq!(first["result"]["kind"], "answered", "{first}");
        assert_eq!(first["result"], second["result"]);
        // The lifetime `caller`: one server, the same process for both questions.
        assert_eq!(after_one.len(), 1, "{method}: {after_one:?}");
        assert_eq!(after_one, after_two);
        assert_eq!(
            server
                .close(Duration::from_secs(5))
                .map(|status| status.code()),
            Some(Some(0))
        );
        assert_eq!(
            still_running(&after_two, Duration::from_secs(2)),
            Vec::<u32>::new()
        );
    }
}

/// Runs `code <words> --request - --json` with `request` on standard input.
fn code_requested(root: &Path, words: &[&str], request: &Value) -> Value {
    let mut child = crate::asking::command()
        .args(words)
        .args(["--request", "-", "--json", "--workspace"])
        .arg(root)
        .env("PATH", path_with_tsrs())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("run code");
    let mut input = child.stdin.take().expect("the input is open");
    writeln!(input, "{request}").expect("write the request");
    drop(input);
    let output = child.wait_with_output().expect("code ends");
    serde_json::from_slice(&output.stdout).expect("the outcome is JSON")
}

#[test]
fn provider_action_transports_preserve_refusals_and_require_write_opt_in() {
    let root = two_files();
    let file = root.path().join("src/data.json");
    std::fs::write(&file, "{}\n").unwrap();
    let before = std::fs::read(&file).unwrap();
    let span = json!({"file":"src/data.json", "start":{"line":1,"column":1}, "end":{"line":1,"column":2}});
    let questions = [
        (
            "change-list",
            "list",
            "change list src/data.json:1:1-1:2 --json",
            json!({"span":span}),
            false,
        ),
        (
            "change-action",
            "action",
            "change action src/data.json:1:1-1:2 --action missing --json",
            json!({"span":span,"action":"missing"}),
            true,
        ),
        (
            "change-imports",
            "imports",
            "change imports src/data.json --json",
            json!({"file":"src/data.json"}),
            true,
        ),
    ];
    let mut reads = Server::start(root.path(), &[]);
    let mut writes = Server::start(root.path(), &["--allow-changes"]);
    for (key, verb, line, request, changes) in questions {
        let output = code(
            root.path(),
            &line.split_ascii_whitespace().collect::<Vec<_>>(),
        );
        assert_eq!(output.status.code(), Some(3), "{key}: {output:?}");
        let expected: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(expected["kind"], "refused");
        assert_eq!(
            code_requested(root.path(), &["change", verb], &request),
            expected,
            "{key}"
        );
        let call = json!({"name":key,"arguments":request});
        let read_call = reads.ask("tools/call", &call);
        if changes {
            assert_eq!(read_call["error"]["code"], -32601, "{key}");
        } else {
            assert_eq!(read_call["result"]["structuredContent"], expected, "{key}");
        }
        assert_eq!(writes.ask(key, &request)["result"], expected, "{key}");
        assert_eq!(
            writes.ask("tools/call", &call)["result"]["structuredContent"],
            expected,
            "{key}"
        );
    }
    assert_eq!(std::fs::read(&file).unwrap(), before);
}

#[test]
fn find_show_and_unused_give_one_outcome_through_the_options_a_request_and_tools_call() {
    assert_pinned_tsrs();
    let root = two_files();
    let questions = [
        (
            "find",
            vec!["find", "greet", "--json"],
            json!({ "kind": "name", "name": ["greet"] }),
        ),
        (
            "show",
            vec!["show", "src/greet.ts#greet", "--json"],
            json!({ "target": { "kind": "symbol", "file": "src/greet.ts", "name": ["greet"] } }),
        ),
        (
            "unused",
            vec!["unused", "src", "--json"],
            json!({ "scope": "src" }),
        ),
    ];
    let mut server = Server::start(root.path(), &[]);
    for (key, line, request) in questions {
        let by_options = code(root.path(), &line);
        let from_the_options: Value = serde_json::from_slice(&by_options.stdout).expect("the outcome is JSON");
        // The hand-known answers: greet is declared once, in src/greet.ts, and the one
        // declaration that nothing uses is `line` in src/main.ts.
        let names = if key == "unused" {
            "src/main.ts"
        } else {
            "src/greet.ts"
        };
        assert_eq!(
            from_the_options["kind"], "answered",
            "{key}: {from_the_options}"
        );
        assert!(
            from_the_options.to_string().contains(names),
            "{key}: {from_the_options}"
        );
        assert_eq!(
            code_requested(root.path(), &[key], &request),
            from_the_options,
            "{key}"
        );
        let called = server.ask("tools/call", &json!({ "name": key, "arguments": request }));
        assert_eq!(
            called["result"]["structuredContent"], from_the_options,
            "{key}"
        );
    }
}

#[test]
fn uses_options_request_and_server_have_the_same_answer() {
    assert_pinned_tsrs();
    let root = two_files();
    let args = ["uses", "src/greet.ts#greet", "--json"];
    let output = code(root.path(), &args);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let expected: Value = serde_json::from_slice(&output.stdout).unwrap();
    let request = greet_request();
    let requested = code_requested(root.path(), &["uses"], &request);
    assert_eq!(requested, expected);
    let mut server = Server::start(root.path(), &[]);
    assert_eq!(server.ask("uses", &request)["result"], expected);
    let called = server.ask("tools/call", &json!({"name":"uses", "arguments":request}));
    assert_eq!(called["result"]["structuredContent"], expected);
    assert_eq!(called["result"]["isError"], false);
}
