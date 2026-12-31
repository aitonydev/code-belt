//! `code-belt serve` as an MCP client sees it: the tool list with its hints, and a malformed message.

use std::io::{BufRead, Write};
use std::time::Duration;

use serde_json::{Value, json};

use super::support::{Server, two_files};

/// `refs` is described by its declaration: its words, its required target, and the definitions that
/// its request names, with no type of an answer.
fn assert_refs_is_described(tools: &[Value]) {
    let refs = tools
        .iter()
        .find(|tool| tool["name"] == "refs")
        .expect("refs is listed");
    assert_eq!(refs["description"], "What refers to a symbol.");
    assert_eq!(refs["inputSchema"]["required"], json!(["target"]));
    let definitions: Vec<&String> = refs["inputSchema"]["$defs"]
        .as_object()
        .expect("definitions")
        .keys()
        .collect();
    assert_eq!(
        definitions,
        [
            "ListExpectation",
            "Position",
            "PositiveU32",
            "Selector_Deserialize",
            "SymbolName",
            "Usage",
            "WorkspacePath"
        ]
    );
}

const READS: [&str; 13] = [
    "ask",
    "can-delete-many",
    "change-list",
    "find",
    "match",
    "probe",
    "probe-runtime",
    "reach",
    "refs",
    "session-status",
    "show",
    "unused",
    "uses",
];

const WITH_CHANGES: [&str; 26] = [
    "ask",
    "can-delete-many",
    "change-action",
    "change-apply",
    "change-batch",
    "change-delete",
    "change-imports",
    "change-list",
    "change-move",
    "change-recover",
    "change-rename",
    "change-replace",
    "change-rewrite",
    "change-rewrite-file",
    "find",
    "match",
    "probe",
    "probe-runtime",
    "reach",
    "refs",
    "session-status",
    "session-stop",
    "setup",
    "show",
    "unused",
    "uses",
];

/// Each tool carries the hints of its declaration. The apply, the delete, the move, the recovery,
/// the rename, provider action, import repair, replacement, batch and both rewrite forms change files,
/// so they are destructive; those eleven
/// with the stop and the setup change state, so none of them is read-only. A replacement, a batch and a rewrite are not
/// idempotent: a second apply finds the file changed, or finds the matches again, so the hint says so.
fn assert_hints(tools: &[Value]) {
    for tool in tools {
        let name = tool["name"].as_str();
        let writes = matches!(
            name,
            Some(
                "change-action"
                    | "change-apply"
                    | "change-batch"
                    | "change-delete"
                    | "change-imports"
                    | "change-move"
                    | "change-recover"
                    | "change-rename"
                    | "change-replace"
                    | "change-rewrite"
                    | "change-rewrite-file"
                    | "session-stop"
                    | "setup"
            )
        );
        let destructive = matches!(
            name,
            Some(
                "change-action"
                    | "change-apply"
                    | "change-batch"
                    | "change-delete"
                    | "change-imports"
                    | "change-move"
                    | "change-recover"
                    | "change-rename"
                    | "change-replace"
                    | "change-rewrite"
                    | "change-rewrite-file"
            )
        );
        let idempotent = !matches!(
            name,
            Some("change-batch" | "change-replace" | "change-rewrite" | "change-rewrite-file")
        );
        let hints = json!({ "readOnlyHint": !writes, "destructiveHint": destructive, "idempotentHint": idempotent, "openWorldHint": false });
        assert_eq!(tool["annotations"], hints, "{}", tool["name"]);
    }
}

#[test]
fn an_mcp_client_lists_each_operation_once_with_the_hints_of_its_declaration() {
    let root = two_files();
    // Each read is listed once, with or without changes, in the order of its key. The rename changes
    // files and the stop changes the kept servers, so each is listed only when changes are allowed.
    for (options, listed_names) in [
        (&[][..], &READS[..]),
        (&["--allow-changes"][..], &WITH_CHANGES[..]),
    ] {
        let mut server = Server::start(root.path(), options);
        let started = server.ask(
            "initialize",
            &json!({ "protocolVersion": "2025-11-25", "capabilities": {}, "clientInfo": { "name": "test", "version": "0" } }),
        );
        assert_eq!(started["result"]["serverInfo"]["name"], "code-belt");
        let listed = server.ask("tools/list", &json!({}));
        println!(
            "code-belt serve {options:?} tools/list: {}",
            listed["result"]
        );
        // Under `--operations` the typed tools follow the one command tool.
        let all = listed["result"]["tools"]
            .as_array()
            .expect("a list of tools");
        assert_eq!(
            all.first().map(|tool| &tool["name"]),
            Some(&json!("code-belt"))
        );
        let tools = all.get(1..).expect("the typed tools");
        let names: Vec<&str> = tools
            .iter()
            .map(|tool| tool["name"].as_str().expect("a name"))
            .collect();
        assert_eq!(names, listed_names);
        if options.contains(&"--allow-changes") {
            let contract: Value = serde_json::from_str(code_contract::generated::operations()).expect("the committed contract");
            let mut declared: Vec<_> = contract["operations"]
                .as_array()
                .expect("declared operations")
                .iter()
                .map(|operation| operation["key"].as_str().expect("operation key"))
                .collect();
            declared.sort_unstable();
            assert_eq!(names, declared, "every declared operation must be served");
        }
        assert_hints(tools);
        assert_refs_is_described(tools);
        assert_eq!(
            server
                .close(Duration::from_secs(5))
                .map(|status| status.code()),
            Some(Some(0))
        );
    }
}

#[test]
fn a_malformed_message_gets_an_error_and_the_server_stays_up() {
    let root = two_files();
    let mut server = Server::start(root.path(), &[]);
    let input = server.input.as_mut().expect("the input is open");
    writeln!(input, "{{not json").expect("write to the server");
    input.flush().expect("flush");
    let mut line = String::new();
    server.output.read_line(&mut line).expect("read the server");
    let answer: Value = serde_json::from_str(&line).expect("one JSON answer");
    assert_eq!(answer["error"]["code"], -32700);
    assert_eq!(server.ask("ping", &json!({}))["result"], json!({}));
    let wrong = server.ask("refs", &json!({ "target": { "kind": "nothing" } }));
    assert_eq!(wrong["error"]["code"], -32602);
}

/// A call of a change that the client did not list is refused by the server, and the file it names
/// keeps its bytes. With `--allow-changes` the same call reaches the operation, so the refusal is the
/// flag's doing and not the request's.
#[test]
fn a_direct_call_of_a_change_without_allow_changes_is_refused_and_writes_nothing() {
    let root = two_files();
    let source = root.path().join("src/greet.ts");
    let before = std::fs::read(&source).expect("the source");
    let rename = json!({
        "name": "change-rename",
        "arguments": {
            "target": { "kind": "symbol", "file": "src/greet.ts", "name": ["greet"] },
            "newName": "hail",
            "apply": true
        }
    });
    let apply = json!({ "name": "change-apply", "arguments": { "plan": {} } });
    let recover = json!({
        "name": "change-recover",
        "arguments": { "receipt": "00000000000000000000000000000000" }
    });

    let mut refused = Server::start(root.path(), &[]);
    let delete = json!({
        "name": "change-delete",
        "arguments": { "target": { "kind": "file", "file": "src/greet.ts" } }
    });
    for call in [&rename, &apply, &recover, &delete] {
        let answer = refused.ask("tools/call", call);
        assert_eq!(answer["error"]["code"], -32601, "{answer}");
        assert!(
            answer["error"]["message"]
                .as_str()
                .is_some_and(|message| message.contains("is served")),
            "{answer}"
        );
    }
    drop(refused);
    assert_eq!(
        std::fs::read(&source).expect("the source"),
        before,
        "a refused call writes nothing"
    );

    let mut allowed = Server::start(root.path(), &["--allow-changes"]);
    let answer = allowed.ask("tools/call", &apply);
    assert!(answer.get("error").is_none(), "{answer}");
    assert!(answer["result"].is_object(), "{answer}");
    let plan = json!({ "name": "change-delete", "arguments": { "target": { "kind": "file", "file": "src/greet.ts" } } });
    let answer = allowed.ask("tools/call", &plan);
    assert!(answer.get("error").is_none(), "{answer}");
    assert!(answer["result"].is_object(), "{answer}");
    assert_eq!(
        std::fs::read(&source).expect("the source"),
        before,
        "a plan writes nothing"
    );
}

/// By default a client sees the command line as one tool, with when to use it, and the answer
/// of a call is the text that the command line prints. A changing command needs the opt-in.
#[test]
fn a_client_sees_one_command_tool_that_answers_as_the_command_line_does() {
    let root = two_files();
    let mut server = Server::spoken(root.path(), &[]);
    let started = server.ask(
        "initialize",
        &json!({ "protocolVersion": "2025-11-25", "capabilities": {} }),
    );
    assert!(
        started["result"]["instructions"]
            .as_str()
            .is_some_and(|told| told.contains("MUST")),
        "{started}"
    );
    let listed = server.ask("tools/list", &json!({}));
    let tools = listed["result"]["tools"].as_array().expect("the tools");
    assert_eq!(tools.len(), 1, "{listed}");
    assert_eq!(tools[0]["name"], "code-belt");
    assert_eq!(tools[0]["annotations"]["readOnlyHint"], true);
    assert!(
        listed["result"].to_string().len() < 2_000,
        "the list stays small: {listed}"
    );
    let call = |words: &[&str]| json!({ "name": "code-belt", "arguments": { "args": words } });
    let answered = server.ask("tools/call", &call(&["refs", "src/greet.ts#greet"]));
    let text = answered["result"]["content"][0]["text"]
        .as_str()
        .expect("text");
    assert_eq!(answered["result"]["isError"], false, "{answered}");
    assert!(text.starts_with("answered: "), "{text}");
    assert!(
        answered["result"].get("structuredContent").is_none(),
        "{answered}"
    );
    // Standard input carries the protocol, so a command that reads it would hang the server.
    for (words, said) in [
        (
            ["change", "rename", "src/greet.ts#greet", "hail"].as_slice(),
            "--allow-changes",
        ),
        (&["refs"], "Usage: code-belt refs"),
        (&["show", "--stdin", "--language", "rust"], "standard input"),
        (&["change", "batch"], "standard input"),
        (
            &["change", "replace", "src/greet.ts#greet", "--with", "-"],
            "standard input",
        ),
    ] {
        let refused = server.ask("tools/call", &call(words));
        assert_eq!(refused["result"]["isError"], true, "{refused}");
        assert!(refused["result"].to_string().contains(said), "{refused}");
    }
    assert_eq!(
        server
            .close(Duration::from_secs(5))
            .map(|status| status.code()),
        Some(Some(0))
    );
}
