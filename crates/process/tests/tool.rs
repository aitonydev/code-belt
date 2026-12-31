//! One typed call: the arguments that carry a request, and the replies that may answer it.
use ait_core::{HostOption, Operation, Outcome, OutcomeKind, Properties};
use ait_process::tool::{Invocation, ToolCallError, decode};
use serde::{Deserialize, Serialize};
use specta::Type;

#[derive(Deserialize, Serialize, Type)]
struct Look {
    name: String,
}

impl Operation for Look {
    const KEY: &'static str = "look";
    const COMMAND: &'static str = "example look sessions";
    const QUESTION: &'static str = "Which records carry this name?";
    const PROPERTIES: Properties = Properties::READ;
    const HOST_OPTIONS: &'static [HostOption] = &[LIMIT, SOURCE, MODE];
    const ENDINGS: &'static [OutcomeKind] = &[OutcomeKind::Answered];
    type Answer = Vec<String>;
    type Gap = String;
    type Refusal = String;
}

const LIMIT: HostOption = HostOption::integer("limit-ms");
const SOURCE: HostOption = HostOption::path("source");
const MODE: HostOption = HostOption::choice("mode", &["call", "kept"]);
const UNDECLARED: HostOption = HostOption::integer("other-ms");

type Reply = Outcome<Vec<String>, String, String>;

const IDENTITY: &str = "ait.contract/1:abc";

fn reply(contract: &str, result: &str) -> Vec<u8> {
    format!(r#"{{"protocol":"ait.contract/1","contract":"{contract}","result":{result}}}"#).into_bytes()
}

#[test]
fn a_request_goes_on_standard_input_after_the_words_of_its_command_and_the_identity_it_expects() {
    let invocation = Invocation::new(&Look { name: "mail".to_owned() }, IDENTITY).unwrap();
    assert_eq!(
        invocation.arguments,
        [
            "look",
            "sessions",
            "--request",
            "-",
            "--json",
            "--contract",
            IDENTITY
        ]
    );
    assert_eq!(invocation.input, br#"{"name":"mail"}"#);
}

#[test]
fn a_reply_under_the_expected_identity_gives_its_outcome() {
    let result = r#"{"kind":"answered","value":["a"],"coverage":{"population":1}}"#;
    let outcome: Reply = decode(&reply(IDENTITY, result), "Example", IDENTITY).unwrap();
    assert_eq!(outcome.kind(), OutcomeKind::Answered);
}

#[test]
fn a_reply_under_another_identity_a_refusal_and_a_bare_outcome_give_no_outcome() {
    let answered = r#"{"kind":"answered","value":[],"coverage":{"population":0}}"#;
    let other = decode::<Reply>(
        &reply("ait.contract/1:other", answered),
        "Example",
        IDENTITY,
    )
    .unwrap_err();
    assert!(matches!(other, ToolCallError::Identity { .. }), "{other}");
    assert_eq!(
        other.to_string(),
        "Example replied with a different contract identity"
    );
    let refusal = r#"{"kind":"protocol_error","reason":"contract_mismatch","detail":"not admitted"}"#;
    let refused = decode::<Reply>(&reply(IDENTITY, refusal), "Example", IDENTITY).unwrap_err();
    assert!(
        matches!(refused, ToolCallError::NotAdmitted { .. }),
        "{refused}"
    );
    assert!(decode::<Reply>(br#"{"kind":"answered"}"#, "Example", IDENTITY).is_err());
}

#[test]
fn a_host_option_the_operation_declares_goes_after_the_identity_with_a_value_of_its_kind() {
    let look = Look { name: "mail".to_owned() };
    let invocation = Invocation::new(&look, IDENTITY)
        .and_then(|call| call.with_option::<Look>(&LIMIT, "400"))
        .and_then(|call| call.with_option::<Look>(&SOURCE, "/tmp/recording.json"))
        .and_then(|call| call.with_option::<Look>(&MODE, "kept"))
        .unwrap();
    assert_eq!(
        invocation.arguments[invocation.arguments.len() - 6..],
        [
            "--limit-ms",
            "400",
            "--source",
            "/tmp/recording.json",
            "--mode",
            "kept"
        ]
    );
}

#[test]
fn an_undeclared_option_and_a_value_of_the_wrong_kind_are_refused_before_a_child_starts() {
    let call = || Invocation::new(&Look { name: "mail".to_owned() }, IDENTITY).unwrap();
    for (option, value) in [
        (&UNDECLARED, "1"),
        (&LIMIT, "soon"),
        (&LIMIT, "-1"),
        (&SOURCE, ""),
        (&MODE, "live"),
    ] {
        let refused = call().with_option::<Look>(option, value).unwrap_err();
        assert!(
            matches!(refused, ToolCallError::HostOption { .. }),
            "{option:?} {value}: {refused}"
        );
    }
}
