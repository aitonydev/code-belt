//! The acceptance of `probe` on fixtures, each site against a key written by hand from the markers
//! of its sources: `type-safety` on each source and guard. The callers other than the command line
//! are in `probe/callers.rs`.

use std::collections::BTreeSet;

use serde_json::{Value, json};

use crate::asking::{code, list, text};
use crate::keys::{make_fixture, workspace};

#[path = "probe/callers.rs"]
mod callers;
#[path = "probe/coupling.rs"]
mod coupling;
#[path = "probe/encapsulation.rs"]
mod encapsulation;
#[path = "probe/injection.rs"]
mod injection;
#[path = "probe/test_reach.rs"]
mod test_reach;

/// The sites of an answer, each as `file:line:column kind detail`.
fn answer_sites(sites: &Value) -> BTreeSet<String> {
    list(sites)
        .iter()
        .map(|site| {
            let span = &site["place"]["span"];
            let class = &site["class"];
            site_line(
                text(&span["file"]),
                &span["start"],
                text(&class["kind"]),
                &detail(class),
            )
        })
        .collect()
}

/// The sites of a hand-written key, in the same form.
fn key_sites(key: &Value) -> BTreeSet<String> {
    list(&key["sites"])
        .iter()
        .map(|site| {
            let position = json!({ "line": site["line"], "column": site["column"] });
            site_line(
                text(&site["file"]),
                &position,
                text(&site["class"]),
                &detail(site),
            )
        })
        .collect()
}

fn site_line(file: &str, position: &Value, kind: &str, detail: &str) -> String {
    format!(
        "{file}:{}:{} {kind} {detail}",
        position["line"], position["column"]
    )
}

/// Asserts that an answer holds the sites and the population of its hand-written key.
fn assert_sites_and_population(answer: &Value, key: &Value) {
    assert_eq!(
        list(&answer["value"]["sites"]).len(),
        list(&key["sites"]).len(),
        "{answer}"
    );
    assert_eq!(
        answer_sites(&answer["value"]["sites"]),
        key_sites(key),
        "{answer}"
    );
    let examined: Vec<&str> = list(&answer["value"]["examined"])
        .iter()
        .map(text)
        .collect();
    let expected: Vec<&str> = list(&key["examined"]).iter().map(text).collect();
    assert_eq!(examined, expected, "{answer}");
}

/// The words that tell one class apart: the source of a crossing.
fn detail(class: &Value) -> String {
    class
        .get("source")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned()
}

fn answer_of(root: &std::path::Path, arguments: &[&str]) -> Value {
    let output = code(root, arguments);
    serde_json::from_slice(&output.stdout).expect("one line of JSON")
}

#[test]
fn the_type_safety_key_holds_for_each_source_and_guard_and_rust_is_a_limit() {
    let key: Value = serde_json::from_str(include_str!("../fixtures/probes/type-safety/key.json")).expect("JSON");
    let root = make_fixture("probes/type-safety");
    let answer = answer_of(
        root.path(),
        &["probe", "type-safety", "--scope", "src", "--json"],
    );

    assert_eq!(text(&answer["kind"]), "incomplete", "{answer}");
    assert_sites_and_population(&answer, &key);
    assert_eq!(answer["coverage"]["gaps"], key["gaps"], "{answer}");

    // A Rust file is named as a limit, never examined.
    let mixed = workspace(
        &[
            ("src/lib.rs", "pub fn total() {}\n"),
            ("src/main.ts", "export const total = 1;\n"),
        ],
        false,
    );
    let answer = answer_of(
        mixed.path(),
        &["probe", "type-safety", "--scope", "src", "--json"],
    );
    assert_eq!(text(&answer["kind"]), "answered", "{answer}");
    let limits: Vec<&str> = list(&answer["value"]["limits"]).iter().map(text).collect();
    assert_eq!(limits, ["other_language"], "{answer}");
    assert!(list(&answer["value"]["sites"]).is_empty(), "{answer}");
}

#[test]
fn probe_text_names_the_source_of_a_crossing_beside_its_line() {
    let root = make_fixture("probes/type-safety");
    let output = code(root.path(), &["probe", "type-safety", "--scope", "src"]);

    assert_eq!(output.status.code(), Some(2), "{output:?}");
    let text = String::from_utf8(output.stdout).expect("text output");
    assert!(
        text.lines()
            .any(|line| { line == "  src/read.ts:1:14  const data = JSON.parse(text);  — JSON.parse" }),
        "{text}"
    );
}

#[test]
fn an_imported_json_reader_is_an_asserted_crossing_at_the_call() {
    let key: Value = serde_json::from_str(include_str!("../fixtures/probes/cross-file/key.json")).expect("JSON");
    let root = make_fixture("probes/cross-file");
    let output = code(
        root.path(),
        &["probe", "type-safety", "--scope", "src/use.ts", "--json"],
    );
    let answer: Value = serde_json::from_slice(&output.stdout).expect("one line of JSON");

    assert_eq!(output.status.code(), Some(0), "{answer}");
    assert_eq!(text(&answer["kind"]), "answered", "{answer}");
    assert_sites_and_population(&answer, &key);
    let [site] = list(&answer["value"]["sites"]) else {
        panic!("one imported crossing: {answer}");
    };
    assert_eq!(
        site["place"]["span"]["end"],
        json!({"line": 3, "column": 53})
    );
    assert_eq!(site["origin"]["source"], "language_provider");
    assert_eq!(site["origin"]["program"]["name"], "tsrs");
}

#[test]
fn an_unresolved_import_used_at_a_cast_is_a_gap() {
    let root = make_fixture("probes/cross-file");
    let output = code(
        root.path(),
        &[
            "probe",
            "type-safety",
            "--scope",
            "src/unresolved.ts",
            "--json",
        ],
    );
    let answer: Value = serde_json::from_slice(&output.stdout).expect("one line of JSON");

    assert_eq!(output.status.code(), Some(2), "{answer}");
    assert_eq!(text(&answer["kind"]), "incomplete", "{answer}");
    assert_eq!(answer["value"]["examined"], json!(["src/unresolved.ts"]));
    assert!(list(&answer["value"]["sites"]).is_empty(), "{answer}");
    assert_eq!(
        answer["coverage"]["gaps"],
        json!([{"kind":"source","gap":{
            "kind":"unresolved_import", "file":"src/unresolved.ts",
            "at":[{"line":1,"column":36}], "specifier":"../lib/missing"
        }}]),
        "{answer}"
    );
}
