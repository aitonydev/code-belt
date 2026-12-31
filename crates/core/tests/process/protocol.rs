//! The real host DTOs retain Serde admission in both generated runtime validators.
use ait_core::{ContractBuilder, Operation, Outcome, OutcomeKind, Properties, WireReply};
use serde_json::json;

#[derive(serde::Deserialize, specta::Type)]
struct Ask {}
impl Operation for Ask {
    const KEY: &'static str = "ask";
    const COMMAND: &'static str = "probe ask";
    const QUESTION: &'static str = "What was asked?";
    const PROPERTIES: Properties = Properties::READ;
    const ENDINGS: &'static [OutcomeKind] = &[OutcomeKind::Answered, OutcomeKind::Incomplete];
    type Answer = String;
    type Gap = String;
    type Refusal = String;
}

#[test]
fn host_replies_and_protocol_refusals_agree_with_native_serde_and_both_validators() {
    let complete = json!({"protocol":"ait.contract/1","contract":"fixture","result":{"kind":"answered","value":"yes","coverage":{"population":1}}});
    let mut cases = vec![(complete.clone(), true)];
    for gaps in [json!(["unread"]), json!([])] {
        let expected = gaps.as_array().unwrap().len() == 1;
        cases.push((json!({"protocol":"ait.contract/1","contract":"fixture","result":{"kind":"incomplete","value":"partial","coverage":{"population":2,"gaps":gaps}}}),expected));
    }
    for reason in [
        "malformed_request",
        "not_a_request_of_this_operation",
        "unreadable_input",
        "takes_no_request",
        "request_too_large",
        "contract_mismatch",
        "invented",
    ] {
        cases.push((json!({"protocol":"ait.contract/1","contract":"fixture","result":{"kind":"protocol_error","reason":reason,"detail":"refused"}}),reason!="invented"));
    }
    for (path, value) in [
        ("protocol", json!("ait.contract/2")),
        (
            "result",
            json!({"kind":"protocol_error","reason":"malformed_request"}),
        ),
        (
            "result",
            json!({"kind":"answered","value":5,"coverage":{"population":1}}),
        ),
        ("extra", json!(true)),
    ] {
        let mut bad = complete.clone();
        bad[path] = value;
        cases.push((bad, false));
    }
    for (wire, expected) in &cases {
        assert_eq!(
            serde_json::from_value::<WireReply<Outcome<String, String, String>>>(wire.clone()).is_ok(),
            *expected,
            "{wire}"
        );
    }
    ait_test::check_projections(
        &std::path::PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").unwrap()),
        &ContractBuilder::new("probe","Probe","probe-contract").op::<Ask>(),
        "import {AskReplySchema} from './output/schemas.ts'; for (const [wire, expected] of fixtures) check('native host reply',AskReplySchema,'output','AskReply',wire,expected);",
        &json!(cases),
    ).unwrap();
}
