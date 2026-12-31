//! Every admitted list uses its own membership, with live inputs and positive coverage.

use serde_json::json;

use super::expecting;
use crate::asking::list;
use crate::graph::answer;
use crate::keys::workspace;

#[test]
fn an_earlier_empty_reference_answer_cannot_hide_a_new_consumer() {
    let root = workspace(
        &[
            ("package.json", r#"{"name":"expect-live","private":true}"#),
            ("src/orphan.ts", "export function lonely() { return 1; }\n"),
        ],
        false,
    );
    let first = expecting(root.path(), &["refs", "src/orphan.ts#lonely"], 0);
    assert_eq!(first["value"]["references"], json!([]));
    std::fs::write(
        root.path().join("src/consumer.ts"),
        "import { lonely } from './orphan'; export const value = lonely();\n",
    )
    .expect("a new live consumer");
    let second = expecting(root.path(), &["refs", "src/orphan.ts#lonely"], 1);
    assert!(
        list(&second["value"]["references"])
            .iter()
            .any(|reference| reference["span"]["file"] == "src/consumer.ts"),
        "{second}"
    );
    assert_ne!(first["value"]["snapshot"], second["value"]["snapshot"]);
}

#[test]
fn uses_none_observes_outgoing_edges_rather_than_the_selected_file() {
    let root = workspace(
        &[
            ("src/main.ts", "export const value = 1;\n"),
            ("src/other.ts", "export const other = 2;\n"),
        ],
        false,
    );
    let empty = expecting(root.path(), &["uses", "src/main.ts"], 0);
    assert_eq!(empty["value"]["moduleEdges"], json!([]));
    std::fs::write(root.path().join("src/main.ts"), "import './other';\n").expect("a live outgoing import");
    let nonempty = expecting(root.path(), &["uses", "src/main.ts"], 1);
    assert_eq!(list(&nonempty["value"]["moduleEdges"]).len(), 1);
    assert_eq!(nonempty["value"]["moduleEdges"][0]["to"], "src/other.ts");
}

#[test]
fn match_none_compares_matches_after_searching_a_real_file() {
    let root = workspace(&[("src/main.ts", "console.log(1);\n")], false);
    let empty = expecting(
        root.path(),
        &[
            "match",
            "--language",
            "typescript",
            "--pattern",
            "console.error($A)",
        ],
        0,
    );
    assert_eq!(empty["value"]["matches"], json!([]));
    assert_eq!(empty["value"]["searched"], json!(["src/main.ts"]));
    let nonempty = expecting(
        root.path(),
        &[
            "match",
            "--language",
            "typescript",
            "--pattern",
            "console.log($A)",
        ],
        1,
    );
    assert_eq!(list(&nonempty["value"]["matches"]).len(), 1);
    assert_eq!(nonempty["value"]["matches"][0]["captures"][0]["text"], "1");
}

#[test]
fn a_zero_population_match_keeps_ordinary_behavior_but_cannot_meet_none() {
    let root = workspace(&[("src/main.ts", "console.log(1);\n")], false);
    let words = ["match", "--language", "rust", "--pattern", "Some($A)"];
    let mut ordinary = words.to_vec();
    ordinary.push("--json");
    let baseline = answer(root.path(), &ordinary, 0);
    assert_eq!(baseline["coverage"]["population"], 0);
    let found = expecting(root.path(), &words, 3);
    assert_eq!(found["refusal"]["kind"], "workspace_not_read");
}

#[test]
fn probe_none_compares_sites_including_a_new_unchecked_boundary() {
    let root = workspace(&[("src/main.ts", "export const value = 1;\n")], false);
    let empty = expecting(root.path(), &["probe", "type-safety"], 0);
    assert_eq!(empty["value"]["sites"], json!([]));
    std::fs::write(
        root.path().join("src/main.ts"),
        "export const input = JSON.parse('{}');\n",
    )
    .expect("an unchecked external value");
    let nonempty = expecting(root.path(), &["probe", "type-safety"], 1);
    assert_eq!(list(&nonempty["value"]["sites"]).len(), 1);
    assert_eq!(nonempty["value"]["sites"][0]["class"]["kind"], "unchecked");
}

#[test]
fn an_empty_probe_population_never_meets_none() {
    let root = tempfile::tempdir().expect("no source files");
    let found = expecting(root.path(), &["probe", "type-safety"], 3);
    assert_eq!(found["refusal"]["kind"], "workspace_not_read");
}

#[test]
fn a_rewrite_does_not_silently_accept_a_list_expectation() {
    let root = tempfile::tempdir().expect("an empty workspace");
    let output = crate::asking::code(
        root.path(),
        &[
            "change",
            "rewrite",
            "--language",
            "typescript",
            "--pattern",
            "console.log($A)",
            "--replacement",
            "console.error($A)",
            "--expect",
            "none",
            "--json",
        ],
    );
    assert_eq!(output.status.code(), Some(64), "{output:?}");
    assert_eq!(output.stdout, Vec::<u8>::new());
    assert!(String::from_utf8_lossy(&output.stderr).contains("unexpected argument '--expect'"));
}
