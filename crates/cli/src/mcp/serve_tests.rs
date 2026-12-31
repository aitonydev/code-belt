//! The server, over bytes in memory: the list of tools and its hints, the two ways to call an
//! operation, the operations that change something, and every malformed message.
use ait_core::{Contract, ContractBuilder, Effect, Operation, Outcome, OutcomeKind, Properties};
use serde::Deserialize;
use serde_json::{Value, json};
use specta::Type;

use std::time::{Duration, Instant};

use super::{Served, serve};
use crate::{Call, Cancellation};

/// A question that changes nothing.
#[derive(Deserialize, Type)]
#[serde(deny_unknown_fields)]
struct Look {
    name: String,
}

impl Operation for Look {
    type Answer = Vec<String>;
    type Gap = String;
    type Refusal = String;
    const ENDINGS: &'static [OutcomeKind] = &[OutcomeKind::Answered];
    const KEY: &'static str = "look";
    const COMMAND: &'static str = "example look";
    const QUESTION: &'static str = "Which records carry this name?";
    const PROPERTIES: Properties = Properties::READ;
}

/// An operation that changes something, with every property the other way round.
#[derive(Deserialize, Type)]
#[serde(deny_unknown_fields)]
struct Erase {
    name: String,
}

impl Operation for Erase {
    const KEY: &'static str = "erase";
    const COMMAND: &'static str = "example erase";
    const QUESTION: &'static str = "Remove the records that carry this name.";
    const PROPERTIES: Properties = Properties::of(Effect::External).destructive().open_world();
    const ENDINGS: &'static [OutcomeKind] = &[OutcomeKind::Answered, OutcomeKind::Refused];
    type Answer = u32;
    type Gap = String;
    type Refusal = String;
}

fn contract() -> Contract {
    ContractBuilder::new("example", "Example", "example-contract")
        .op::<Look>()
        .op::<Erase>()
        .build()
}

fn served() -> Served<'static> {
    Served::new(&contract(), "1.2.3")
        .op(|call: &Call, look: Look| {
            // The name `slow` is a question that takes five seconds unless it is cancelled.
            // The name `panic` is a fault of the operation itself.
            assert_ne!(look.name, "panic", "the operation broke");
            let started = Instant::now();
            while look.name == "slow" && !call.cancelled().is_cancelled() && started.elapsed() < Duration::from_secs(5) {
                std::thread::sleep(Duration::from_millis(5));
            }
            let found: Outcome<Vec<String>, String, String> = if call.cancelled().is_cancelled() {
                Outcome::Cancelled {}
            } else {
                Outcome::settle(vec![format!("{}-1", look.name)], 1, Vec::new())
            };
            call.settle(&found, |_| "found: one record".to_owned())
        })
        .op(|call: &Call, erase: Erase| {
            let refused: Outcome<u32, String, String> = Outcome::Refused { refusal: format!("{} is held", erase.name) };
            call.settle(&refused, |_| "refused: the record is held".to_owned())
        })
}

/// Every answer of the server to these lines, one value for each line it wrote.
fn exchange(allow_changes: bool, lines: &[&str]) -> Vec<Value> {
    exchange_with(served(), allow_changes, lines)
}

fn exchange_with(mut served: Served<'static>, allow_changes: bool, lines: &[&str]) -> Vec<Value> {
    let input = lines.join("\n");
    let mut output = Vec::new();
    serve(
        &mut served,
        allow_changes,
        Cancellation::default(),
        Cancellation::default(),
        std::io::Cursor::new(input.into_bytes()),
        &mut output,
    )
    .expect("the output is memory");
    String::from_utf8(output)
        .expect("the server writes text")
        .lines()
        .map(|line| serde_json::from_str(line).expect("each line is one JSON value"))
        .collect()
}

const LIST: &str = r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#;

#[test]
fn an_aliased_directional_request_still_has_the_mcp_object_root() {
    #[derive(Deserialize, serde::Serialize, Type)]
    struct MaybeLook {
        #[serde(default)]
        labels: Vec<String>,
    }
    assert!(serde_json::from_value::<MaybeLook>(json!({})).is_ok());
    let catalog = ContractBuilder::new("example", "Example", "example-contract")
        .operation::<MaybeLook, String>("look", "example look", "Which labels?")
        .build();
    let mut served = Served::new(&catalog, "1.2.3").entry(
        "look",
        "Which labels?",
        Properties::READ,
        Box::new(|_, _| Err("only listing".to_owned())),
    );
    let mut output = Vec::new();
    serve(
        &mut served,
        false,
        Cancellation::default(),
        Cancellation::default(),
        LIST.as_bytes(),
        &mut output,
    )
    .unwrap();
    let response: Value = serde_json::from_slice(&output).unwrap();
    let input = &response["result"]["tools"][0]["inputSchema"];
    assert!(
        input.get("$ref").is_none(),
        "the phase alias must expose its object body"
    );
    assert_eq!(input["properties"]["labels"]["type"], "array");
    assert!(input.get("required").is_none());
    assert_eq!(input["type"], "object");
    assert_eq!(input["title"], "MaybeLook");
}

fn names(answer: &Value) -> Vec<&str> {
    answer["result"]["tools"]
        .as_array()
        .expect("a list of tools")
        .iter()
        .map(|tool| tool["name"].as_str().expect("a name"))
        .collect()
}

#[test]
fn an_operation_that_changes_something_is_listed_only_when_changes_are_allowed() {
    assert_eq!(names(&exchange(false, &[LIST])[0]), ["look"]);
    assert_eq!(names(&exchange(true, &[LIST])[0]), ["erase", "look"]);
}

#[test]
fn each_tool_says_its_question_and_has_the_hints_of_its_declaration() {
    let answer = &exchange(true, &[LIST])[0];
    let tools = answer["result"]["tools"].as_array().expect("tools");
    let by_name = |name: &str| {
        tools
            .iter()
            .find(|tool| tool["name"] == name)
            .expect("the tool is listed")
    };
    // Written by hand from the two declarations above.
    assert_eq!(
        by_name("look")["description"],
        "Which records carry this name?"
    );
    assert_eq!(
        by_name("look")["annotations"],
        json!({"readOnlyHint": true, "destructiveHint": false, "idempotentHint": true, "openWorldHint": false})
    );
    assert_eq!(
        by_name("erase")["description"],
        "Remove the records that carry this name."
    );
    assert_eq!(
        by_name("erase")["annotations"],
        json!({"readOnlyHint": false, "destructiveHint": true, "idempotentHint": false, "openWorldHint": true})
    );
    // The input schema is the request type of the contract, with the definitions it may name.
    let input = &by_name("look")["inputSchema"];
    assert_eq!(
        by_name("look")
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect::<Vec<_>>(),
        ["annotations", "description", "inputSchema", "name"]
    );
    assert_eq!(input["type"], "object");
    assert_eq!(input["required"], json!(["name"]));
    assert_eq!(input["properties"]["name"]["type"], "string");
}

const LOOK_PLAIN: &str = r#"{"jsonrpc":"2.0","id":"a","method":"look","params":{"name":"mill"}}"#;
const LOOK_TOOL: &str =
    r#"{"jsonrpc":"2.0","id":"b","method":"tools/call","params":{"name":"look","arguments":{"name":"mill"}}}"#;

#[test]
fn a_tool_call_answers_with_the_text_of_the_command_line_and_the_plain_method_with_the_outcome() {
    let answers = exchange(false, &[LOOK_PLAIN, LOOK_TOOL]);
    // The wire form of `Outcome::Answered` with the value ["mill-1"], as the contract writes it.
    let outcome = json!({"kind": "answered", "value": ["mill-1"], "coverage": {"population": 1}});
    assert_eq!(
        answers[0],
        json!({"jsonrpc": "2.0", "id": "a", "result": outcome})
    );
    assert_eq!(
        answers[1]["result"],
        json!({"content": [{"type": "text", "text": "found: one record"}], "isError": false})
    );
}

#[test]
fn a_tool_call_that_ends_refused_is_an_error_result_with_its_text() {
    let erase = r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"erase","arguments":{"name":"mill"}}}"#;
    assert_eq!(
        exchange(true, &[erase])[0]["result"],
        json!({"content": [{"type": "text", "text": "refused: the record is held"}], "isError": true})
    );
}

#[test]
fn a_structured_server_answers_a_tool_call_with_the_outcome_and_its_json() {
    let mut structured = served();
    structured.structured = true;
    let answers = exchange_with(structured, false, &[LOOK_TOOL]);
    let outcome = json!({"kind": "answered", "value": ["mill-1"], "coverage": {"population": 1}});
    assert_eq!(answers[0]["result"]["structuredContent"], outcome);
    assert_eq!(answers[0]["result"]["isError"], false);
    assert_eq!(
        answers[0]["result"]["content"][0]["text"],
        r#"{"coverage":{"population":1},"kind":"answered","value":["mill-1"]}"#
    );
}

#[test]
fn an_operation_that_changes_something_is_not_answered_unless_allowed() {
    let erase = r#"{"jsonrpc":"2.0","id":7,"method":"erase","params":{"name":"mill"}}"#;
    assert_eq!(exchange(false, &[erase])[0]["error"]["code"], json!(-32601));
    assert_eq!(
        exchange(true, &[erase])[0]["result"],
        json!({"kind": "refused", "refusal": "mill is held"})
    );
}

#[test]
fn a_malformed_message_gets_its_error_and_the_server_answers_the_next_one() {
    let answers = exchange(
        false,
        &[
            "{not json",
            r#"{"id":2,"method":"ping"}"#,
            r#"{"jsonrpc":"2.0","id":3,"method":"nothing"}"#,
            r#"{"jsonrpc":"2.0","id":4,"method":"look","params":{"name":3}}"#,
            r#"{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"look","arguments":{"other":1}}}"#,
            r#"{"jsonrpc":"2.0","id":6,"method":"tools/call","params":{}}"#,
            r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
            "",
            r#"{"jsonrpc":"2.0","id":8,"method":"ping"}"#,
        ],
    );
    let codes: Vec<(Value, Value)> = answers
        .iter()
        .map(|answer| (answer["id"].clone(), answer["error"]["code"].clone()))
        .collect();
    assert_eq!(
        codes,
        [
            (Value::Null, json!(-32700)),
            (json!(2), json!(-32600)),
            (json!(3), json!(-32601)),
            (json!(4), json!(-32602)),
            // A request that the tool cannot read is the tool's error, for the caller to correct.
            (json!(5), Value::Null),
            (json!(6), json!(-32602)),
            // The notification and the empty line get no answer.
            (json!(8), Value::Null),
        ]
    );
    assert_eq!(answers[4]["result"]["isError"], true);
    assert_eq!(answers[6]["result"], json!({}));
}

#[test]
fn initialize_names_the_tool_the_protocol_and_the_tools_capability() {
    let answer = &exchange(
        false,
        &[
            r#"{"jsonrpc":"2.0","id":0,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"test","version":"0"}}}"#,
        ],
    )[0];
    assert_eq!(
        answer["result"],
        json!({
            "protocolVersion": "2025-11-25",
            "capabilities": {"tools": {"listChanged": false}},
            "serverInfo": {"name": "example", "version": "1.2.3"},
        })
    );
}

#[test]
fn a_cancelled_server_reads_no_further_message() {
    let cancellation = Cancellation::default();
    cancellation.cancel();
    let mut output = Vec::new();
    serve(
        &mut served(),
        false,
        cancellation.clone(),
        cancellation,
        LIST.as_bytes(),
        &mut output,
    )
    .expect("the output is memory");
    assert_eq!(output, b"");
}

const SLOW: &str = r#"{"jsonrpc":"2.0","id":9,"method":"look","params":{"name":"slow"}}"#;

/// The answers to these lines, and how long the server took.
fn timed(lines: &[&str]) -> (Vec<Value>, Duration) {
    let started = Instant::now();
    let answers = exchange(false, lines);
    (answers, started.elapsed())
}

#[test]
fn a_request_in_progress_ends_cancelled_by_either_form_of_cancellation_and_the_next_is_answered() {
    for cancel in [
        r#"{"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":9,"reason":"no longer needed"}}"#,
        r#"{"jsonrpc":"2.0","method":"$/cancelRequest","params":{"id":9}}"#,
    ] {
        let (answers, took) = timed(&[
            SLOW,
            cancel,
            r#"{"jsonrpc":"2.0","id":10,"method":"look","params":{"name":"mill"}}"#,
        ]);
        assert_eq!(answers.len(), 2, "{answers:?}");
        assert_eq!(answers[0]["id"], 9);
        assert_eq!(answers[0]["result"], json!({"kind": "cancelled"}));
        // The cancellation belonged to request 9 alone.
        assert_eq!(answers[1]["result"]["kind"], "answered", "{cancel}");
        assert!(took < Duration::from_secs(3), "{took:?} for {cancel}");
    }
}

#[test]
fn a_cancellation_of_another_request_leaves_the_one_in_progress_alone() {
    let (answers, took) = timed(&[
        SLOW,
        r#"{"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":8}}"#,
        r#"{"jsonrpc":"2.0","id":10,"method":"ping"}"#,
    ]);
    assert_eq!(answers[0]["result"]["kind"], "answered");
    assert!(took >= Duration::from_secs(5), "{took:?}");
}

#[test]
fn a_request_that_was_cancelled_before_it_started_ends_cancelled_at_once() {
    let (answers, took) = timed(&[
        r#"{"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":9}}"#,
        SLOW,
    ]);
    assert_eq!(answers[0]["result"], json!({"kind": "cancelled"}));
    assert!(took < Duration::from_secs(3), "{took:?}");
}

#[test]
fn a_closed_input_still_answers_the_request_that_was_read() {
    let (answers, _) = timed(&[r#"{"jsonrpc":"2.0","id":3,"method":"look","params":{"name":"mill"}}"#]);
    assert_eq!(answers[0]["result"]["kind"], "answered");
}

#[test]
fn a_panic_of_an_operation_ends_unavailable_and_the_server_answers_the_next_message() {
    let answers = exchange(
        false,
        &[
            r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"look","arguments":{"name":"panic"}}}"#,
            r#"{"jsonrpc":"2.0","id":2,"method":"look","params":{"name":"panic"}}"#,
            r#"{"jsonrpc":"2.0","id":3,"method":"look","params":{"name":"ada"}}"#,
        ],
    );
    assert_eq!(answers.len(), 3, "{answers:?}");
    let told = &answers[0]["result"];
    assert_eq!(told["isError"], true, "{answers:?}");
    assert!(
        told["content"][0]["text"]
            .as_str()
            .expect("the text of the ending")
            .contains("stopped at a fault of its own: assertion `left != right` failed: the operation broke\n  left: \"panic\"\n right: \"panic\""),
        "{told}"
    );
    assert_eq!(answers[1]["result"]["kind"], "unavailable", "{answers:?}");
    assert_eq!(
        answers[2]["result"],
        json!({"kind": "answered", "value": ["ada-1"], "coverage": {"population": 1}})
    );
}

/// A reader whose every read fails, as a broken pipe or an unreadable file does.
struct Unreadable;

impl std::io::Read for Unreadable {
    fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
        Err(std::io::Error::other("the input is unreadable"))
    }
}

#[test]
fn a_read_error_of_the_input_ends_the_server_with_an_error_after_the_lines_read() {
    let input = std::io::BufReader::new(std::io::Read::chain(
        std::io::Cursor::new(format!("{LIST}\n").into_bytes()),
        Unreadable,
    ));
    let mut output = Vec::new();
    let ended = serve(
        &mut served(),
        false,
        Cancellation::default(),
        Cancellation::default(),
        input,
        &mut output,
    );
    let error = ended.expect_err("an unreadable input is an error, not the end of the input");
    let message = error.to_string();
    assert!(message.contains("cannot read standard input"), "{message}");
    assert!(message.contains("the input is unreadable"), "{message}");
    let answers: Vec<Value> = String::from_utf8(output)
        .expect("the server writes text")
        .lines()
        .map(|line| serde_json::from_str(line).expect("each line is one JSON value"))
        .collect();
    assert_eq!(answers.len(), 1, "{answers:?}");
    assert_eq!(answers[0]["id"], 1);
}

#[test]
fn contract_id_answers_the_identity_of_the_contract_that_the_tool_serves() {
    let answers = exchange(
        false,
        &[r#"{"jsonrpc":"2.0","id":1,"method":"contract/id"}"#],
    );
    let identity = contract_identity();
    assert!(identity.starts_with("ait.contract/1:"), "{identity}");
    assert_eq!(answers[0]["result"], json!({ "identity": identity }));
}

fn contract_identity() -> String {
    let list: Value = serde_json::from_str(contract().operations()).unwrap();
    list["identity"].as_str().unwrap().to_owned()
}

#[test]
#[should_panic(expected = "reserved method")]
fn an_operation_cannot_take_the_key_of_a_method_that_serve_answers_itself() {
    let catalog = ContractBuilder::new("example", "Example", "example-contract")
        .operation::<Look, String>("contract/id", "example id", "Which identity?")
        .build();
    let _ = Served::new(&catalog, "1.2.3").entry(
        "contract/id",
        "Which identity?",
        Properties::READ,
        Box::new(|_, _| Err("never".to_owned())),
    );
}

fn spoken() -> Served<'static> {
    served().instructions("Ask before a change.").command(
        "example",
        "Runs one command of example.",
        |call, words, allow| {
            if words == ["erase"] && !allow {
                return Err(clap::Command::new("example").error(
                    clap::error::ErrorKind::ArgumentConflict,
                    "no change is allowed",
                ));
            }
            let found: Outcome<Vec<String>, String, String> = Outcome::settle(words.to_vec(), 1, Vec::new());
            Ok(call.settle(&found, |_| format!("ran: {}", words.join(" "))))
        },
    )
}

#[test]
fn a_tool_with_a_command_lists_it_alone_and_tells_its_instructions() {
    let answers = exchange_with(
        spoken(),
        false,
        &[
            r#"{"jsonrpc":"2.0","id":0,"method":"initialize","params":{}}"#,
            LIST,
        ],
    );
    assert_eq!(answers[0]["result"]["instructions"], "Ask before a change.");
    let tools = answers[1]["result"]["tools"].as_array().expect("the tools");
    assert_eq!(tools.len(), 1, "{tools:?}");
    assert_eq!(tools[0]["name"], "example");
    assert_eq!(tools[0]["annotations"]["readOnlyHint"], true);
    assert_eq!(tools[0]["inputSchema"]["required"], json!(["args"]));
    let mut typed = spoken();
    typed.typed = true;
    let listed = exchange_with(typed, false, &[LIST]);
    let names: Vec<&str> = listed[0]["result"]["tools"]
        .as_array()
        .expect("the tools")
        .iter()
        .filter_map(|tool| tool["name"].as_str())
        .collect();
    assert_eq!(names, ["example", "look"]);
}

#[test]
fn a_command_answers_its_words_and_says_why_words_are_no_command() {
    let call = |args: &str| {
        format!(r#"{{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{{"name":"example","arguments":{args}}}}}"#)
    };
    let (ran, refused, unread) = (
        call(r#"{"args":["look","mill"]}"#),
        call(r#"{"args":["erase"]}"#),
        call(r#"{"args":"look"}"#),
    );
    let answers = exchange_with(spoken(), false, &[&ran, &refused, &unread]);
    assert_eq!(
        answers[0]["result"],
        json!({"content": [{"type": "text", "text": "ran: look mill"}], "isError": false})
    );
    assert_eq!(answers[1]["result"]["isError"], true);
    assert!(
        answers[1]["result"]["content"][0]["text"]
            .as_str()
            .expect("the reason")
            .contains("no change is allowed"),
        "{answers:?}"
    );
    assert_eq!(answers[2]["result"]["isError"], true);
    // The same words are answered once the server may change something.
    let allowed = exchange_with(spoken(), true, &[&refused]);
    assert_eq!(allowed[0]["result"]["content"][0]["text"], "ran: erase");
}
