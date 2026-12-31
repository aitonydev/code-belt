use std::ffi::OsString;

use super::cli::*;
use super::support::*;
use crate::Cancellation;

#[test]
fn a_request_of_the_limit_is_read_and_one_byte_more_ends_64_before_it_is_parsed() {
    // `{"name":"` and `"}` are 11 bytes; the name fills the rest of the limit.
    let at_limit = format!("{{\"name\":\"{}\"}}", "a".repeat(LIMIT - 11));
    assert_eq!(at_limit.len(), LIMIT);
    let line = [
        "example",
        "look",
        "--root",
        "/srv",
        "--request",
        "-",
        "--json",
    ];
    let read = call(&example(), &line, at_limit.as_bytes());
    assert_eq!(read.exit, 0, "{read:?}");
    events();
    let over = format!("{at_limit} ");
    let refused = call(&example(), &line, over.as_bytes());
    assert_eq!(
        (refused.exit, refused.stdout.as_str()),
        (
            64,
            "{\"kind\":\"protocol_error\",\"reason\":\"request_too_large\",\"detail\":\"the request is longer than the limit of this executable, 96 bytes\"}"
        )
    );
    assert_eq!(events(), Vec::<String>::new());
    // An input that never ends is refused after the limit and one byte, not read to its end.
    let words = line.iter().map(OsString::from).collect();
    let endless = example().conclude(words, Cancellation::default(), &mut std::io::repeat(b' '));
    assert_eq!(endless.exit, 64);
}

#[test]
fn the_host_settles_the_outcome_and_the_text_cannot_change_its_ending() {
    let ended = |name: &str| {
        let line = ["example", "look", "--name", name, "--root", "/srv"];
        let conclusion = call(&example(), &line, b"");
        (conclusion.exit, conclusion.stdout)
    };
    assert_eq!(ended("mail"), (0, "answered".to_owned()));
    // The expectation is not met: an answer, with 1.
    assert_eq!(ended("nothing"), (1, "answered".to_owned()));
    // The text says "answered", and the refusal still ends 3.
    assert_eq!(ended("held"), (3, "answered".to_owned()));
    let panicked = call(
        &example(),
        &["example", "look", "--name", "panic", "--root", "/srv"],
        b"",
    );
    assert_eq!(panicked.exit, 4);
    assert!(
        panicked
            .stdout
            .contains("example look stopped at a fault of its own: the index is out of bounds"),
        "{}",
        panicked.stdout
    );
}

#[test]
fn request_agreement_refuses_before_input_admission_and_effects_and_frames_the_same_host() {
    struct Untouched;
    impl std::io::Read for Untouched {
        fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
            panic!("mismatch read stdin");
        }
    }
    let executable = example();
    let operations: serde_json::Value = serde_json::from_str(contract().operations()).unwrap();
    let identity = operations["identity"].as_str().unwrap();

    let mut words = [
        "example",
        "look",
        "--root",
        "/srv",
        "--request",
        "-",
        "--json",
        "--contract",
        "ait.contract/0:old",
    ];
    let refused = executable.conclude(
        words.iter().map(OsString::from).collect(),
        Cancellation::default(),
        &mut Untouched,
    );
    assert_eq!(refused.exit, 64);
    let reply: serde_json::Value = serde_json::from_str(&refused.stdout).unwrap();
    assert_eq!(reply["contract"], identity);
    assert_eq!(reply["result"]["reason"], "contract_mismatch");
    assert_eq!(
        events(),
        Vec::<String>::new(),
        "no admission or handler on skew"
    );
    *words.last_mut().unwrap() = identity;
    let answered = call(&executable, &words, br#"{"name":"mail"}"#);
    let reply: serde_json::Value = serde_json::from_str(&answered.stdout).unwrap();
    assert_eq!(answered.exit, 0);
    assert_eq!(reply["protocol"], "ait.contract/1");
    assert_eq!(reply["contract"], identity);
    assert_eq!(
        reply["result"],
        serde_json::json!({"kind":"answered","value":["/srv/mail"],"coverage":{"population":1}})
    );
    assert_eq!(events(), ["admit Some(\"/srv\")", "look mail under /srv"]);
    let too_large = call(&executable, &words, &[b' '; LIMIT + 1]);
    let reply: serde_json::Value = serde_json::from_str(&too_large.stdout).unwrap();
    assert_eq!(too_large.exit, 64);
    assert_eq!(reply["result"]["reason"], "request_too_large");
    assert_eq!(events(), Vec::<String>::new());
}
