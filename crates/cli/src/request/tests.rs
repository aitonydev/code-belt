//! A request on standard input, exercised without starting a process: the same outcome as the
//! options, and each way a request is refused.
use std::ffi::OsString;

use ait_core::{Operation, Outcome, OutcomeKind, Properties};
use clap::{Args, Parser, Subcommand};
use serde::Deserialize;
use specta::Type;

use super::{Answer, answer, conclude_request, requested};
use crate::conclusion::Conclusion;
use crate::dispatch::conclude;
use crate::{Call, Cancellation, Settled};

/// The request of `probe ask`: a name, and how many times to say it.
#[derive(Debug, Deserialize, Type)]
#[serde(deny_unknown_fields)]
struct Ask {
    name: String,
    times: u32,
}

impl Operation for Ask {
    const KEY: &'static str = "ask";
    const COMMAND: &'static str = "probe ask";
    const QUESTION: &'static str = "Say a name a number of times.";
    const PROPERTIES: Properties = Properties::READ;
    const ENDINGS: &'static [OutcomeKind] = &[OutcomeKind::Answered, OutcomeKind::Refused];
    type Answer = Vec<String>;
    type Gap = String;
    type Refusal = String;
}

/// The options of `probe ask` that are not part of the request.
#[derive(Debug, Args)]
struct Room {
    /// The room where the name is said.
    #[arg(long)]
    room: Option<String>,
}

#[derive(Debug, Parser)]
#[command(name = "probe", about = "Answers probe questions.")]
struct Probe {
    #[command(subcommand)]
    operation: Verb,
}

#[derive(Debug, Subcommand)]
enum Verb {
    /// Say a name a number of times.
    Ask {
        /// The name.
        #[arg(long)]
        name: String,
        /// How many times.
        #[arg(long)]
        times: u32,
        #[command(flatten)]
        room: Room,
    },
    /// Say nothing.
    Quiet,
}

/// The one function that both paths call once they hold the request.
fn say(call: &Call, ask: Ask, room: Room) -> Settled {
    let Ask { name, times } = ask;
    let outcome: Outcome<Vec<String>, String, String> = if times == 0 {
        Outcome::Refused { refusal: "say it at least once".to_owned() }
    } else {
        let here = room.room.unwrap_or_else(|| "hall".to_owned());
        let said = (0..times).map(|_| format!("{name} in the {here}"));
        Outcome::settle(said.collect(), times, Vec::new())
    };
    call.settle(&outcome, |outcome| outcome.kind().as_str().to_owned())
}

fn by_options(line: &[&str]) -> Conclusion {
    conclude(
        line.iter().map(OsString::from),
        Cancellation::default(),
        None,
        |call: &Call, probe: Probe| match probe.operation {
            Verb::Ask { name, times, room } => say(call, Ask { name, times }, room),
            Verb::Quiet => unreachable!("not asked"),
        },
    )
}

fn contract() -> ait_core::Contract {
    ait_core::ContractBuilder::new("probe", "Probe", "probe-contract")
        .op::<Ask>()
        .build()
}
fn tool() -> crate::Tool {
    crate::Tool::from_contract(&contract(), crate::Build::new("0", None, None))
}

fn by_request(line: &[&str], input: &str) -> Conclusion {
    let answers: Vec<Answer<'_>> = vec![answer::<Ask, Room>(say)];
    conclude_request::<Probe>(
        &tool(),
        line.iter().map(OsString::from).collect(),
        Cancellation::default(),
        answers,
        &mut input.as_bytes(),
    )
}

#[test]
fn a_request_and_the_options_reach_the_same_outcome_byte_for_byte() {
    let options = by_options(&[
        "probe", "ask", "--name", "Ada", "--times", "2", "--room", "attic", "--json",
    ]);
    let request = by_request(
        &[
            "probe",
            "ask",
            "--room",
            "attic",
            "--request",
            "-",
            "--json",
        ],
        r#"{"name": "Ada", "times": 2}"#,
    );
    // Worked by hand: two sayings, a population of two, no gap.
    assert_eq!(
        options.stdout,
        r#"{"kind":"answered","value":["Ada in the attic","Ada in the attic"],"coverage":{"population":2}}"#
    );
    assert_eq!(request, options);
    let refused = by_request(
        &["probe", "ask", "--request=-"],
        r#"{"name": "Ada", "times": 0}"#,
    );
    assert_eq!(
        refused,
        by_options(&["probe", "ask", "--name", "Ada", "--times", "0"])
    );
    assert_eq!((refused.stdout.as_str(), refused.exit), ("refused", 3));
}

#[test]
fn text_that_is_not_json_is_a_protocol_error_with_exit_64() {
    let json = by_request(&["probe", "ask", "--request", "-", "--json"], "{name: Ada");
    assert_eq!(json.exit, 64);
    assert_eq!(
        json.stdout,
        r#"{"kind":"protocol_error","reason":"malformed_request","detail":"key must be a string at line 1 column 2"}"#
    );
    assert_eq!(json.stderr, "");
    let text = by_request(&["probe", "ask", "--request", "-"], "");
    assert_eq!((text.stdout.as_str(), text.exit), ("", 64));
    assert_eq!(
        text.stderr,
        "the request on standard input was not admitted: malformed_request: EOF while parsing a value at line 1 column 0"
    );
}

#[test]
fn json_that_the_request_type_refuses_names_the_field() {
    for (input, detail) in [
        (r#"{"name": "Ada"}"#, "missing field `times`"),
        (
            r#"{"name": "Ada", "times": 1, "loud": true}"#,
            "unknown field `loud`",
        ),
        (r#"{"name": "Ada", "times": -1}"#, "invalid value"),
    ] {
        let refused = by_request(&["probe", "ask", "--request", "-", "--json"], input);
        assert_eq!(refused.exit, 64, "{input}");
        let value: serde_json::Value = serde_json::from_str(&refused.stdout).unwrap();
        assert_eq!(
            value["reason"], "not_a_request_of_this_operation",
            "{input}"
        );
        assert!(
            value["detail"].as_str().unwrap().starts_with(detail),
            "{input}: {}",
            value["detail"]
        );
    }
}

#[test]
fn an_operation_without_an_answer_takes_no_request() {
    let refused = by_request(&["probe", "quiet", "--request", "-", "--json"], "{}");
    assert_eq!(refused.exit, 64);
    assert_eq!(
        refused.stdout,
        r#"{"kind":"protocol_error","reason":"takes_no_request","detail":"probe quiet answers no request on standard input"}"#
    );
}

#[test]
fn an_option_of_the_request_beside_the_request_is_not_well_formed() {
    for line in [
        &["probe", "ask", "--name", "Ada", "--request", "-"][..],
        &["probe", "ask", "--request", "request.json"][..],
    ] {
        let refused = by_request(line, r#"{"name": "Ada", "times": 1}"#);
        assert_eq!(
            (refused.stdout.as_str(), refused.exit),
            ("", 64),
            "{line:?}"
        );
        assert!(refused.stderr.starts_with("error: "), "{}", refused.stderr);
    }
}

#[test]
fn a_request_is_asked_for_only_before_a_lone_double_hyphen() {
    let line = |words: &[&str]| words.iter().map(OsString::from).collect::<Vec<_>>();
    assert!(requested(&line(&["probe", "ask", "--request", "-"])));
    assert!(requested(&line(&["probe", "ask", "--request=-"])));
    assert!(!requested(&line(&["probe", "ask", "--", "--request"])));
    assert!(!requested(&line(&["--request", "ask"])));
}

#[test]
fn a_panic_of_an_operation_asked_by_request_ends_unavailable_with_4_and_never_101() {
    let broken = |_: &Call, _: Ask, _: Room| -> Settled { panic!("the index is out of bounds") };
    let answers: Vec<Answer<'_>> = vec![answer::<Ask, Room>(broken)];
    let ended = conclude_request::<Probe>(
        &tool(),
        ["probe", "ask", "--request", "-", "--json"]
            .iter()
            .map(OsString::from)
            .collect(),
        Cancellation::default(),
        answers,
        &mut r#"{"name": "Ada", "times": 1}"#.as_bytes(),
    );
    assert_eq!(ended.exit, 4, "{ended:?}");
    assert_eq!(
        ended.stdout,
        r#"{"kind":"unavailable","missing":{"what":"probe ask stopped at a fault of its own: the index is out of bounds","getItWith":"a build of the tool without this fault; report the command line and standard error"}}"#
    );
}

#[test]
fn agreement_refuses_skew_before_reading_or_running_and_frames_native_errors() {
    struct Unreadable;
    impl std::io::Read for Unreadable {
        fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
            panic!("skew must refuse before stdin");
        }
    }
    let contract = contract();
    let list: serde_json::Value = serde_json::from_str(contract.operations()).unwrap();
    let identity = list["identity"].as_str().unwrap();
    let tool = crate::Tool::from_contract(&contract, crate::Build::new("0", None, None));

    let mut words = [
        "probe",
        "ask",
        "--request",
        "-",
        "--json",
        "--contract",
        "ait.contract/99:old",
    ];
    let ended = conclude_request::<Probe>(
        &tool,
        words.iter().map(OsString::from).collect(),
        Cancellation::default(),
        vec![answer::<Ask, Room>(|_, _, _| {
            panic!("skew must refuse before handler")
        })],
        &mut Unreadable,
    );
    let reply: serde_json::Value = serde_json::from_str(&ended.stdout).unwrap();
    assert_eq!(ended.exit, 64);
    assert_eq!(
        reply,
        serde_json::json!({"protocol":"ait.contract/1", "contract":identity, "result":{"kind":"protocol_error", "reason":"contract_mismatch", "detail":"the caller's contract does not match this native operation"}})
    );
    *words.last_mut().unwrap() = identity;
    for (input, exit, result) in [
        (
            "",
            64,
            r#"{"detail":"EOF while parsing a value at line 1 column 0","kind":"protocol_error","reason":"malformed_request"}"#,
        ),
        (
            r#"{"name":"Ada","times":1}"#,
            0,
            r#"{"coverage":{"population":1},"kind":"answered","value":["Ada in the hall"]}"#,
        ),
    ] {
        let ended = by_request(&words, input);
        assert_eq!(ended.exit, exit);
        assert_eq!(
            ended.stdout,
            format!(r#"{{"protocol":"ait.contract/1","contract":"{identity}","result":{result}}}"#)
        );
    }
}

#[test]
fn a_portable_list_does_not_authorize_an_unbound_native_request() {
    let contract = contract();
    let operations = contract.operations();
    let list: serde_json::Value = serde_json::from_str(operations).unwrap();
    let identity = list["identity"].as_str().unwrap();
    let options = super::with_request(clap::Command::new("probe ask"));
    let matches = options
        .try_get_matches_from(["--request", "-", "--json", "--contract", identity])
        .unwrap();
    let native = crate::Tool::from_contract(&contract, crate::Build::new("0", None, None));
    let wrong = super::Agreement::check(&matches, &native, "probe ask", "another key")
        .err()
        .unwrap();
    let result: serde_json::Value = serde_json::from_str(&wrong.stdout).unwrap();
    assert_eq!(result["result"]["reason"], "contract_mismatch");
    let list_only = crate::Tool::new(operations, crate::Build::new("0", None, None));
    assert!(super::Agreement::check(&matches, &list_only, "probe ask", Ask::KEY).is_err());
}
