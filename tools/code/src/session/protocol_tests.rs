use std::path::PathBuf;
use std::time::Duration;

use lsp_server::{Message, RequestId, Response};
use lsp_types::request::{References, Shutdown};

use super::pipeline::Flight;
use super::request::{CONTENT_MODIFIED, REQUEST_CANCELLED, REQUEST_FAILED, SERVER_CANCELLED, UNCODED};
use crate::session::{Budget, FailureKind, NoAnswer, Session};

/// A session with no server behind it: a response error needs no transport to be read.
fn session() -> Session {
    Session {
        transport: None,
        pending: None,
        ended: None,
        closed: None,
        next_id: 1,
        bound: Duration::from_secs(1),
        workspace: PathBuf::new(),
        schema_content_remaining: 0,
        leaving: Vec::new(),
        startup: None,
    }
}

/// The failure that the answer of the server to a `Shutdown` request becomes, when the server
/// answers with an error of `code-belt` and `message`.
fn failed_with(code: i32, message: &str) -> NoAnswer {
    let id = RequestId::from(1);
    let answer = Message::Response(Response::new_err(id.clone(), code, message.to_owned()));
    let failed = |kind: FailureKind, reason: String| NoAnswer::Failed(kind, reason);
    session()
        .answer_to::<Shutdown>(
            answer,
            &id,
            &failed,
            Budget::after(Duration::from_secs(1)),
            &|| false,
        )
        .expect_err("an error response is a failure")
}

#[test]
fn a_response_error_takes_its_kind_from_its_code_and_never_from_its_message() {
    for (code, message, kind) in [
        (
            CONTENT_MODIFIED,
            "the analysis moved on",
            FailureKind::ContentModified,
        ),
        (
            REQUEST_CANCELLED,
            "the request was dropped",
            FailureKind::Unsettled,
        ),
        (
            SERVER_CANCELLED,
            "the server is busy",
            FailureKind::Unsettled,
        ),
        (REQUEST_FAILED, "no such rename", FailureKind::Declined),
        (UNCODED, "would break an interface", FailureKind::Declined),
        (-32603, "content modified", FailureKind::Permanent),
        (-32601, "server cancelled", FailureKind::Permanent),
    ] {
        assert_eq!(
            failed_with(code, message),
            NoAnswer::Failed(kind, message.to_owned()),
            "code {code} with message {message:?}"
        );
    }
}

fn location(line: u32) -> serde_json::Value {
    serde_json::json!({
        "uri": "file:///work/a.ts",
        "range": {
            "start": {"line": line, "character": 0},
            "end": {"line": line, "character": 1}
        }
    })
}

#[test]
fn pipelined_answers_land_in_the_order_of_the_requests_whatever_order_they_arrive_in() {
    let mut flight = Flight::<References>::new(3);
    for (number, place) in [(1, 0), (2, 1), (3, 2)] {
        flight.sent(RequestId::from(number), place, number);
    }
    let answer = |number: i32, line: u32| Response::new_ok(RequestId::from(number), serde_json::json!([location(line)]));
    assert!(flight.take(answer(3, 30)));
    assert!(flight.take(answer(1, 10)));
    assert_eq!(flight.in_flight(), 1);
    assert!(flight.take(Response::new_ok(
        RequestId::from(2),
        serde_json::Value::Null
    )));
    let lines: Vec<_> = flight
        .answers
        .iter()
        .map(|answer| {
            answer.as_ref().map(|places| {
                places
                    .iter()
                    .flatten()
                    .map(|at| at.range.start.line)
                    .collect::<Vec<_>>()
            })
        })
        .collect();
    assert_eq!(lines, [Some(vec![10]), Some(vec![]), Some(vec![30])]);
}

#[test]
fn an_error_an_unknown_answer_or_a_malformed_one_leaves_no_answer_for_the_caller_to_ask_again() {
    let mut flight = Flight::<References>::new(2);
    flight.sent(RequestId::from(1), 0, 1);
    flight.sent(RequestId::from(2), 1, 2);
    let error = Response::new_err(RequestId::from(1), CONTENT_MODIFIED, "moved on".to_owned());
    assert!(flight.take(error));
    assert!(flight.take(Response::new_ok(
        RequestId::from(2),
        serde_json::json!("not places")
    )));
    assert!(!flight.take(Response::new_ok(
        RequestId::from(9),
        serde_json::Value::Null
    )));
    assert!(flight.answers.iter().all(Option::is_none));
    assert_eq!(flight.in_flight(), 0);
}
