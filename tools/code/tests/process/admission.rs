//! Admission and population through the real CLI. Expected outcomes come from the slice 2
//! design: unsupported files are named gaps, and a parsed empty file counts as examined.

use serde_json::Value;

use crate::asking::code;
use crate::keys::{make_fixture, workspace};

#[path = "admission/completeness.rs"]
mod completeness;
#[path = "admission/coverage.rs"]
mod coverage;
#[path = "admission/expectations.rs"]
mod expectations;

#[path = "admission/languages.rs"]
mod languages;

fn answer(root: &std::path::Path, args: &[&str]) -> (i32, Value) {
    let output = code(root, args);
    let status = output.status.code().expect("code exits normally");
    let answer = serde_json::from_slice(&output.stdout).expect("one JSON answer");
    (status, answer)
}

fn has_gap(answer: &Value, file: &str) -> bool {
    answer["coverage"]["gaps"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|gap| gap["file"].as_str() == Some(file))
}

fn has_language_gap(answer: &Value, file: &str, language: &str) -> bool {
    answer["coverage"]["gaps"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|gap| {
            gap["kind"] == "unread_language" && gap["file"].as_str() == Some(file) && gap["language"].as_str() == Some(language)
        })
}

fn refused_for_no_supported_sources(root: &std::path::Path, args: &[&str]) -> Value {
    let (status, answer) = answer(root, args);
    assert_eq!(status, 3, "{answer}");
    assert_eq!(answer["kind"], "refused", "{answer}");
    assert_eq!(answer["refusal"]["kind"], "workspace_not_read", "{answer}");
    answer
}

fn refused_for_no_provider(root: &std::path::Path, args: &[&str], file: &str) {
    let (status, answer) = answer(root, args);
    assert_eq!(status, 3, "{answer}");
    assert_eq!(answer["kind"], "refused", "{answer}");
    assert_eq!(
        answer["refusal"],
        serde_json::json!({"kind":"no_provider_for_file","file":file}),
        "{answer}"
    );
}

fn incomplete_with_language_gap(root: &std::path::Path, args: &[&str], file: &str, language: &str) -> Value {
    let (status, answer) = answer(root, args);
    assert_eq!(status, 2, "{answer}");
    assert_eq!(answer["kind"], "incomplete", "{answer}");
    assert!(has_language_gap(&answer, file, language), "{answer}");
    answer
}

fn one_examined_file(root: &std::path::Path, args: &[&str]) -> Value {
    let (status, answer) = answer(root, args);
    assert_eq!(status, 0, "{answer}");
    assert_eq!(answer["kind"], "answered", "{answer}");
    assert_eq!(answer["coverage"]["population"], 1, "{answer}");
    answer
}

#[test]
fn a_python_place_without_its_qualified_provider_is_unavailable() {
    let root = make_fixture("admission-python");
    let output = crate::asking::command()
        .args(["find", "--at", "target.py:1:10", "--json", "--workspace"])
        .arg(root.path())
        .env_remove("CODE_BELT_BASEDPYRIGHT_DIR")
        .env("XDG_DATA_HOME", root.path().join("no-programs"))
        .output()
        .expect("Code Belt answers without its Python provider");
    assert_eq!(output.status.code(), Some(4), "{output:?}");
    let answer: Value = serde_json::from_slice(&output.stdout).expect("one JSON answer");
    assert_eq!(
        answer,
        serde_json::json!({
            "kind":"unavailable",
            "missing":{
                "what":"the pinned basedpyright 1.40.3 Python language server and Node runtime",
                "getItWith":"Run `./code-belt-setup python` in the folder of the binary release, or `cargo run --locked -p ait-release --example code-belt-setup -- python` in a source checkout. Another copy of that release works too: name its package folder in CODE_BELT_BASEDPYRIGHT_DIR"
            }
        }),
        "{answer}"
    );
}

#[test]
fn find_lists_the_names_it_can_read_and_names_the_unqualified_language() {
    let root = workspace(
        &[
            ("build.py", "def needle():\n    return 1\n"),
            ("build.sh", "needle() { printf ready; }\n"),
            ("Entry.kt", "class Entry { fun needle() = 2 }\n"),
            ("target.ts", "export function needle() {}\n"),
        ],
        false,
    );
    let (status, answer) = answer(root.path(), &["find", "needle", "--json"]);
    assert_eq!(status, 2, "{answer}");
    assert_eq!(answer["kind"], "incomplete", "{answer}");
    assert_eq!(answer["coverage"]["population"], 3, "{answer}");
    assert_eq!(
        answer["coverage"]["gaps"],
        serde_json::json!([{"kind":"unread_language","file":"Entry.kt","language":"kt"}]),
        "{answer}"
    );
    let files: Vec<_> = crate::asking::list(&answer["value"]["found"])
        .iter()
        .map(|found| crate::asking::text(&found["declaration"]["span"]["file"]))
        .collect();
    assert_eq!(files, ["build.py", "build.sh", "target.ts"], "{answer}");
}

#[test]
fn find_counts_a_parsed_file_with_no_matching_declaration() {
    let root = make_fixture("admission-no-declarations");
    let answer = one_examined_file(root.path(), &["find", "missing_name", "--json"]);
    assert_eq!(answer["value"]["found"], serde_json::json!([]));
}

#[test]
fn find_finds_a_typescript_escaped_identifier_by_its_decoded_name_or_names_the_gap() {
    let root = make_fixture("admission-escaped");
    let (_, answer) = answer(root.path(), &["find", "abc", "--json"]);
    let decoded_match = answer["value"]["found"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|item| item["name"] == serde_json::json!(["abc"]));
    let named_gap = has_gap(&answer, "src/escaped.ts");
    assert!(decoded_match || named_gap, "{answer}");
    assert_eq!(
        answer["kind"],
        if decoded_match {
            "answered"
        } else {
            "incomplete"
        },
        "{answer}"
    );
}

#[test]
fn positive_search_rules_out_unrelated_plain_source_but_preserves_uncertain_negatives() {
    let root = workspace(
        &[
            ("item.ts", "export function needle() {}\n"),
            ("package.kt", "class Package\n"),
            ("fragment.sh", "if then\n"),
        ],
        false,
    );
    let (status, found) = answer(root.path(), &["find", "needle", "--json"]);
    assert_eq!(status, 0, "{found}");
    assert_eq!(
        found["value"]["found"][0]["declaration"]["span"]["file"],
        "item.ts"
    );
    let (status, missing) = answer(
        root.path(),
        &["find", "absent", "--expect", "none", "--json"],
    );
    assert_eq!(status, 2, "{missing}");
    assert!(
        has_gap(&missing, "package.kt") && has_gap(&missing, "fragment.sh"),
        "{missing}"
    );
}

#[test]
fn a_positive_hit_cannot_close_a_second_possible_declaration() {
    let root = workspace(
        &[
            ("item.ts", "export function needle() {}\n"),
            ("package.kt", "fun needle() {}\n"),
            ("fragment.sh", "needle() {\n"),
            ("Entry.java", r"class Entry { int n\u0065edle; }"),
            ("view.vue", r"<script>const n\u0065edle = 1</script>"),
        ],
        false,
    );
    let (status, found) = answer(root.path(), &["find", "needle", "--json"]);
    assert_eq!(status, 2, "{found}");
    for file in ["package.kt", "fragment.sh", "Entry.java", "view.vue"] {
        assert!(has_gap(&found, file), "{file}: {found}");
    }
}
