use super::cli::*;
use super::protocol::*;
use crate::conclusion::Conclusion;

#[test]
fn every_other_ending_in_the_protocol_form_leaves_standard_output_empty() {
    let cases = [
        (
            "absent",
            4,
            r#"{"kind":"unavailable","missing":{"what":"a cached token","getItWith":"refresh"}}"#,
        ),
        ("held", 3, r#"{"kind":"refused","refusal":"held"}"#),
        (
            "partial",
            2,
            r#"{"kind":"incomplete","value":"t-partial","coverage":{"population":2,"gaps":["one gap"]}}"#,
        ),
    ];
    for (member, exit, outcome) in cases {
        let ended = call(
            &protocol_tool(),
            &["proto", "headers", "--member", member, "--form", "protocol"],
            b"",
        );
        assert_eq!(
            ended,
            Conclusion { stdout: String::new(), stderr: outcome.to_owned(), exit },
            "{member}"
        );
    }
}

#[test]
fn without_the_protocol_form_an_operation_answers_as_every_other() {
    let text = call(
        &protocol_tool(),
        &["proto", "headers", "--member", "ada"],
        b"",
    );
    assert_eq!((text.exit, text.stdout.as_str()), (0, "the text form"));
    let json = call(
        &protocol_tool(),
        &["proto", "headers", "--member", "ada", "--json"],
        b"",
    );
    assert_eq!(
        (json.exit, json.stdout.as_str(), json.stderr.as_str()),
        (
            0,
            r#"{"kind":"answered","value":"t-ada","coverage":{"population":1}}"#,
            ""
        )
    );
}

#[test]
fn the_protocol_form_is_one_value_never_beside_json_and_only_where_declared() {
    for line in [
        &[
            "proto", "headers", "--member", "ada", "--form", "protocol", "--json",
        ][..],
        &["proto", "headers", "--member", "ada", "--form", "json"],
        &[
            "proto",
            "headers",
            "--form",
            "protocol",
            "--request",
            "-",
            "--json",
        ],
    ] {
        let refused = call(&protocol_tool(), line, br#"{"member":"ada"}"#);
        assert_eq!(
            (refused.exit, refused.stdout.as_str()),
            (64, ""),
            "{line:?}"
        );
    }
    let undeclared = call(
        &example(),
        &[
            "example", "look", "--name", "mail", "--root", "/srv", "--form", "protocol",
        ],
        b"",
    );
    assert_eq!((undeclared.exit, undeclared.stdout.as_str()), (64, ""));
    assert!(
        undeclared.stderr.contains("--form"),
        "{}",
        undeclared.stderr
    );
}
