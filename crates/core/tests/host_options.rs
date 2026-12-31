//! An option of the command line beside the request is declared with the operation, and the
//! generated files carry it, so that a TypeScript caller types it instead of spelling it.
use ait_core::{ContractBuilder, HostOption, Operation, OutcomeKind, Properties};
use serde::Deserialize;
use serde_json::{Value, json};
use specta::Type;

#[derive(Deserialize, Type)]
struct Hosted;

impl Operation for Hosted {
    const KEY: &'static str = "hosted";
    const COMMAND: &'static str = "code hosted";
    const QUESTION: &'static str = "Which places name this symbol?";
    const PROPERTIES: Properties = Properties::READ;
    const HOST_OPTIONS: &'static [HostOption] = &[
        HostOption::choice("sessions", &["call", "kept"]),
        HostOption::integer("deadline-ms"),
        HostOption::path("recording"),
    ];
    const ENDINGS: &'static [OutcomeKind] = &[OutcomeKind::Answered];
    type Answer = u32;
    type Gap = String;
    type Refusal = String;
}

#[derive(Deserialize, Type)]
struct Plain;

impl Operation for Plain {
    const KEY: &'static str = "plain";
    const COMMAND: &'static str = "code plain";
    const QUESTION: &'static str = "Which places name this symbol?";
    const PROPERTIES: Properties = Properties::READ;
    const ENDINGS: &'static [OutcomeKind] = &[OutcomeKind::Answered];
    type Answer = u32;
    type Gap = String;
    type Refusal = String;
}

#[test]
fn an_option_beside_the_request_is_in_the_list_and_types_the_generated_call() {
    let contract = ContractBuilder::new("code", "Code", "code-contract")
        .op::<Hosted>()
        .op::<Plain>();
    let files = contract.files().expect("the files of a sound contract");
    let file = |name: &str| {
        files
            .iter()
            .find(|(path, _)| *path == name)
            .map(|(_, text)| text.as_str())
            .expect("the contract writes this file")
    };
    let list: Value = serde_json::from_str(file("operations.json")).expect("the list is JSON");
    assert_eq!(
        list["operations"][0]["hostOptions"],
        json!([
            {"name": "sessions", "values": ["call", "kept"]},
            {"name": "deadline-ms", "kind": "integer"},
            {"name": "recording", "kind": "path"}
        ])
    );
    assert!(list["operations"][1].get("hostOptions").is_none());
    let rpc = file("rpc.ts");
    assert!(
        rpc.contains(r#"options: { "sessions"?: "call" | "kept"; "deadline-ms"?: number; "recording"?: string }"#),
        "{rpc}"
    );
    assert!(
        rpc.contains(r#"options: ["sessions", "deadline-ms", "recording"]"#),
        "{rpc}"
    );
    assert!(rpc.contains("options: Record<string, never>"), "{rpc}");
}
