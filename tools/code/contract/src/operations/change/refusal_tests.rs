//! The message of each reason a change is refused, written out by hand for every kind. Each reason
//! is read from its wire form, so the cases also hold the name of each kind.

use super::refusal::ChangeRefusal;

/// Each kind of refusal on the wire, and its message.
const CASES: [(&str, &str); 18] = [
    (
        r#"{"kind":"not_a_name","name":"1x"}"#,
        r#""1x" is no identifier"#,
    ),
    (
        r#"{"kind":"name_taken","name":"assist","at":[{"file":"src/lib.rs","start":{"line":3,"column":5},"end":{"line":3,"column":6}},{"file":"src/shapes.rs","start":{"line":9,"column":1},"end":{"line":9,"column":2}}]}"#,
        "assist is already spelled in code where the rename edits: src/lib.rs:3:5, src/shapes.rs:9:1",
    ),
    (
        r#"{"kind":"check_not_run","check":"cargo check","output":"no cargo"}"#,
        "`cargo check` could not run, so nothing was written: no cargo",
    ),
    (
        r#"{"kind":"unsafe_target","file":"src/lib.rs","reason":"a link"}"#,
        "src/lib.rs is not a file a change can write: a link",
    ),
    (
        r#"{"kind":"unsupported_writer","reason":"no rename"}"#,
        "this platform cannot write safely: no rename",
    ),
    (
        r#"{"kind":"malformed_plan","reason":"two edits overlap"}"#,
        "the plan is malformed: two edits overlap",
    ),
    (
        r#"{"kind":"receipt_not_written","reason":"disk full"}"#,
        "the receipt of prior file states was not written: disk full",
    ),
    (
        r#"{"kind":"receipt_unknown","receipt":"00ff"}"#,
        "no receipt has the identifier 00ff, or its manifest does not hold together",
    ),
    (
        r#"{"kind":"rewrite_unknown_capture","capture":"NOPE"}"#,
        "the template names $NOPE, which the pattern does not capture",
    ),
    (
        r#"{"kind":"pattern_not_admitted","reason":"empty"}"#,
        "the pattern is not admitted: empty",
    ),
    (
        r#"{"kind":"rewrite_overlap","first":{"file":"src/lib.rs","start":{"line":35,"column":5},"end":{"line":35,"column":6}},"second":{"file":"src/lib.rs","start":{"line":35,"column":12},"end":{"line":35,"column":13}}}"#,
        "two matches overlap, so one rewrite cannot write both: src/lib.rs:35:5 and src/lib.rs:35:12",
    ),
    (
        r#"{"kind":"rewritten_not_parsed","file":"a.py"}"#,
        "the rewrite leaves a.py without a valid syntax tree, so nothing was written",
    ),
    (
        r#"{"kind":"replacement_empty"}"#,
        "the new text is empty, so nothing was written",
    ),
    (
        r#"{"kind":"replacement_not_parsed","reason":"fn x("}"#,
        "the new text does not parse: fn x(",
    ),
    (
        r#"{"kind":"replacement_declarations","declared":["a","b"]}"#,
        "the new text must declare exactly one item, and it declares 2",
    ),
    (
        r#"{"kind":"replacement_not_read","reason":"not UTF-8"}"#,
        "the new text could not be read: not UTF-8",
    ),
    (
        r#"{"kind":"target_spans_several","declarations":[{"file":"src/a.ts","start":{"line":1,"column":1},"end":{"line":1,"column":2}},{"file":"src/a.ts","start":{"line":4,"column":1},"end":{"line":4,"column":2}}]}"#,
        "the symbol has 2 declarations, and a replacement takes one: src/a.ts:1:1, src/a.ts:4:1",
    ),
    (
        r#"{"kind":"target_not_outlined","name":"inner"}"#,
        "inner is local to a body, so it has no declaration of its own to replace",
    ),
];

#[test]
fn each_refusal_of_a_change_reads_as_its_message() {
    for (wire, message) in CASES {
        let refusal: ChangeRefusal = serde_json::from_str(wire).expect("a refusal");
        assert_eq!(refusal.to_string(), message, "{wire}");
    }
}
