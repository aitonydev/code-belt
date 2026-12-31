//! The generated contract files: what the toolkit makes from the operations of one tool.
//!
//! Every expectation here is written by hand. The contract crates of the tools also compare
//! their committed files with what this code makes, so a change of the form shows there too.
use ait_core::{ContractBuilder, Outcome};
use ait_test::{assert_operations, assert_types};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use specta::Type;

/// A tool's own types, as small as they can be: two requests, an answer, a gap and a refusal.
#[derive(Deserialize, Type, Serialize)]
struct Find {
    name: String,
}
#[derive(Deserialize, Type, Serialize)]
struct Show {
    line: u32,
}
#[derive(Deserialize, Type, Serialize)]
struct Lines {
    lines: Vec<String>,
}
#[derive(Deserialize, Type, Serialize)]
struct Unread {
    file: String,
}
#[derive(Deserialize, Type, Serialize)]
struct NotFound {}

type Ending = Outcome<Lines, Unread, NotFound>;

fn example() -> ContractBuilder {
    ContractBuilder::new("example", "Example", "example-contract")
        .operation::<Find, Ending>("find", "example find", "Where a name is.")
        .operation::<Show, Ending>("show", "example show", "What a line holds.")
}

#[test]
fn the_same_catalog_produces_directional_projections_with_portable_rules() {
    use ait_core::{Refinement, Rule};
    let files = example()
        .refine::<Show>(&[Refinement {
            path: &["line"],
            rules: &[Rule::Number { minimum: 1, maximum: 4_294_967_295, integer: true }],
        }])
        .projections()
        .unwrap();
    let file = |name| &files.iter().find(|(key, _)| *key == name).unwrap().1;
    let schema: Value = serde_json::from_str(file("input/schema.json")).unwrap();
    assert_eq!(
        schema["$defs"]["Show"]["allOf"][1]["properties"]["line"]["minimum"],
        1
    );
    assert!(file("input/types.ts").contains("export type Show ="));
    assert!(file("output/types.ts").contains("export type FindOutcome ="));
    assert!(file("input/schemas.ts").contains("value >= 1"));
    assert!(file("output/schemas.ts").contains("FindOutcomeSchema"));
}

#[test]
fn an_unknown_refinement_path_is_a_generation_error() {
    use ait_core::{Refinement, Rule};
    let error = example()
        .refine::<Show>(&[Refinement {
            path: &["notAField"],
            rules: &[Rule::Number { minimum: 1, maximum: 4_294_967_295, integer: true }],
        }])
        .projections()
        .unwrap_err();
    assert!(error.contains("unknown field path"), "{error}");
}

#[test]
fn concrete_aliases_keep_their_rust_names_across_all_exporters() {
    let files: std::collections::BTreeMap<_, _> = example()
        .alias::<ait_core::Effected<Lines, NotFound>>("Effected")
        .files()
        .unwrap()
        .into_iter()
        .collect();
    let input: Value = serde_json::from_str(files.get("input/schema.json").unwrap()).unwrap();
    let output: Value = serde_json::from_str(files.get("output/schema.json").unwrap()).unwrap();
    assert!(input["$defs"].get("Effected").is_some());
    assert!(output["$defs"].get("Effected").is_some());
    assert!(!files.get("types.ts").unwrap().contains("virtual::"));
}

#[test]
fn an_unqualified_wide_integer_is_a_generation_error() {
    #[derive(serde::Serialize, specta::Type)]
    struct Unqualified {
        count: u64,
    }
    let error = ContractBuilder::new("wide", "Wide", "wide-contract")
        .value::<Unqualified>("wide")
        .projections()
        .unwrap_err();
    assert!(error.starts_with("TypeScript:"), "{error}");
}

#[test]
fn serde_renamed_nominal_types_keep_their_own_refinements() {
    mod first {
        #[derive(serde::Deserialize, serde::Serialize, specta::Type)]
        #[serde(rename = "First")]
        pub(super) struct Same {
            line: u32,
        }
    }
    mod second {
        #[derive(serde::Deserialize, serde::Serialize, specta::Type)]
        #[serde(rename = "Second")]
        pub(super) struct Same {
            line: u32,
        }
    }
    let files = ContractBuilder::new("names", "Names", "names-contract")
        .operation::<first::Same, Ending>("first", "names first", "The first.")
        .operation::<second::Same, Ending>("second", "names second", "The second.")
        .refine::<first::Same>(&[ait_core::Refinement {
            path: &["line"],
            rules: &[ait_core::Rule::Number { minimum: 1, maximum: 4_294_967_295, integer: true }],
        }])
        .projections()
        .unwrap();
    let schema: Value = serde_json::from_str(
        &files
            .iter()
            .find(|(name, _)| *name == "input/schema.json")
            .unwrap()
            .1,
    )
    .unwrap();
    assert_eq!(
        schema["$defs"]["First"]["allOf"][1]["properties"]["line"]["minimum"],
        1
    );
    assert!(schema["$defs"]["Second"].get("allOf").is_none());
}

/// The keys of an object are in the order of the alphabet, as in every committed file.
#[test]
fn the_operation_list_names_the_tool_and_each_operation_in_the_order_given() {
    assert_operations(
        &serde_json::from_str(&example().schema()).unwrap(),
        &example().operations(),
        &["example find", "example show"],
    );
    assert_eq!(
        {
            let mut value: Value = serde_json::from_str(&example().operations()).unwrap();
            for key in ["identity", "protocol", "exitCodes"] {
                value.as_object_mut().unwrap().remove(key);
            }
            format!("{}\n", serde_json::to_string_pretty(&value).unwrap())
        },
        r#"{
  "operations": [
    {
      "command": "example find",
      "key": "find",
      "outcome": "FindOutcome",
      "reply": "FindReply",
      "request": "Find",
      "summary": "Where a name is."
    },
    {
      "command": "example show",
      "key": "show",
      "outcome": "ShowOutcome",
      "reply": "ShowReply",
      "request": "Show",
      "summary": "What a line holds."
    }
  ],
  "tool": "example"
}
"#
    );
}

#[test]
fn the_schema_maps_each_operation_key_to_its_request_and_its_outcome() {
    let text = example().schema();
    assert!(text.ends_with("}\n"), "the file ends with one line ending");
    let schema: Value = serde_json::from_str(&text).expect("the schema is JSON");
    assert_eq!(
        schema["$schema"],
        "https://json-schema.org/draft/2020-12/schema"
    );
    assert_eq!(schema["title"], "ExampleOperations");
    assert_eq!(
        schema["description"],
        "Each operation of Example, with its request and its outcome. Made from the Rust types of the crate example-contract; not edited by hand."
    );
    assert_eq!(schema["required"], json!(["find", "show"]));
    assert_eq!(schema["additionalProperties"], false);
    assert_eq!(
        schema["properties"]["show"],
        json!({
            "description": "What a line holds.",
            "type": "object",
            "properties": {
                "request": { "$ref": "#/$defs/Show" },
                "outcome": { "$ref": "#/$defs/ShowOutcome" },
            },
            "required": ["request", "outcome"],
            "additionalProperties": false,
        })
    );
}

/// The shared outcome is generic, so the schema names its form for one operation after the
/// request. Every other type keeps its own name, and nothing else joins.
#[test]
fn the_schema_holds_each_type_once_and_names_each_outcome_after_its_request() {
    let schema: Value = serde_json::from_str(&example().schema()).expect("the schema is JSON");
    assert_types(
        &schema,
        &[
            "Find",
            "FindOutcome",
            "FindReply",
            "Lines",
            "Missing",
            "NotFound",
            "ProtocolError",
            "ProtocolErrorReason",
            "ProtocolVersion",
            "Show",
            "ShowOutcome",
            "ShowReply",
            "Unread",
            "Whole",
        ],
    );
    assert_eq!(
        schema["$defs"]["FindOutcome"]["description"],
        "How one call of `example find` ends. A caller reads `kind` first."
    );
    assert_eq!(
        schema["$defs"]["ShowOutcome"]["description"],
        "How one call of `example show` ends. A caller reads `kind` first."
    );
    assert_eq!(
        schema["$defs"]["Show"]["properties"]["line"]["type"],
        "integer"
    );
}

#[test]
#[should_panic(expected = "the operation find, or its request type Show, is in the contract already")]
fn a_second_operation_with_a_key_of_the_contract_is_refused() {
    let _ = example().operation::<Show, Ending>("find", "example find", "A second find.");
}

#[test]
#[should_panic(expected = "the operation locate, or its request type Find, is in the contract already")]
fn a_second_operation_with_a_request_type_of_the_contract_is_refused() {
    let _ = example().operation::<Find, Ending>("locate", "example locate", "Find, again.");
}

/// The host binds each operation to the Rust type of its request, so the contract keeps that type
/// beside the key: a binding of another type with the same key is told apart.
#[test]
fn each_operation_keeps_the_rust_type_of_its_request_beside_its_key() {
    let contract = example();
    let requests: Vec<(&str, std::any::TypeId)> = contract.requests().collect();
    assert_eq!(
        requests,
        [
            ("find", std::any::TypeId::of::<Find>()),
            ("show", std::any::TypeId::of::<Show>()),
        ]
    );
    assert_ne!(requests[0].1, std::any::TypeId::of::<Show>());
}

#[test]
fn identity_covers_directional_shapes_portable_policies_metadata_and_host_version() {
    let list = |contract: ContractBuilder| serde_json::from_str::<Value>(&contract.operations()).unwrap();
    let base = list(example());
    assert_eq!(
        base,
        list(example()),
        "repeatable, independent of transient TypeIds"
    );
    assert_eq!(base["protocol"], "ait.contract/1");
    assert_eq!(
        base["exitCodes"],
        json!({"answered":[0,1],"incomplete":[2],"refused":[3],"unavailable":[4],"cancelled":[130],"protocol_error":[64]})
    );
    assert!(
        base["identity"]
            .as_str()
            .unwrap()
            .starts_with("ait.contract/1:")
    );
    let refined = example().refine::<Show>(&[ait_core::Refinement {
        path: &["line"],
        rules: &[ait_core::Rule::Number { minimum: 1, maximum: 4_294_967_295, integer: true }],
    }]);
    assert_ne!(
        base["identity"],
        list(refined)["identity"],
        "policy changes refuse old SDKs"
    );
    let metadata = ContractBuilder::new("example", "Example", "example-contract")
        .operation::<Find, Ending>("find", "example find", "A changed question.")
        .operation::<Show, Ending>("show", "example show", "What a line holds.");
    assert_ne!(base["identity"], list(metadata)["identity"]);
    let input = ContractBuilder::new("example", "Example", "example-contract").operation::<Show, Ending>(
        "find",
        "example find",
        "Where a name is.",
    );
    let output = ContractBuilder::new("example", "Example", "example-contract").operation::<Find, String>(
        "find",
        "example find",
        "Where a name is.",
    );
    let original = list(
        ContractBuilder::new("example", "Example", "example-contract").operation::<Find, Ending>(
            "find",
            "example find",
            "Where a name is.",
        ),
    );
    assert_ne!(original["identity"], list(input)["identity"]);
    assert_ne!(original["identity"], list(output)["identity"]);
}

#[test]
fn a_built_contract_holds_the_text_of_the_generated_files_and_an_embedded_one_reads_the_same_text() {
    let files = example().files().unwrap();
    let text = |name| {
        files
            .iter()
            .find(|(key, _)| *key == name)
            .unwrap()
            .1
            .as_str()
    };
    let built = example().build();
    assert_eq!(built.operations(), text("operations.json"));
    assert_eq!(built.schema(), text("schema.json"));
    let embedded = ait_core::Contract::embedded(
        Box::leak(built.operations().to_owned().into_boxed_str()),
        Box::leak(built.schema().to_owned().into_boxed_str()),
    );
    assert_eq!(embedded, built);
}
