//! `uses` and the implementations of `refs` for Rust, on rust-analyzer, checked against the
//! hand-written key of the Rust construct fixture (`tests/fixtures/rust-constructs/key.json`).
//! A test fails when rust-analyzer is missing; none reaches the network.

use serde_json::{Value, json};

use crate::asking::{code, list, text, workspace_root};
use crate::implementations::assert_implementations;
use crate::keys::make_fixture;
use crate::uses::calls;

fn key() -> Value {
    let path = workspace_root().join("tools/code/tests/fixtures/rust-constructs/key.json");
    serde_json::from_slice(&std::fs::read(path).expect("the Rust construct key")).expect("the key is JSON")
}

/// The one outcome of `code <operation> <target> --json`, with the exit code it ended with.
fn ask(root: &std::path::Path, operation: &str, target: &str) -> (Option<i32>, Value) {
    let output = code(root, &[operation, target, "--json"]);
    let outcome = serde_json::from_slice(&output.stdout).expect("one outcome of the operation, on standard output");
    (output.status.code(), outcome)
}

/// Asks `uses` of each question of a key, and holds each answer to the calls that its entry gives.
fn assert_keyed_calls(root: &std::path::Path, keyed: &serde_json::Map<String, Value>) {
    assert_eq!(keyed.len(), 3, "the key asks three questions");
    for (target, expected) in keyed {
        let (exit, outcome) = ask(root, "uses", target);
        assert_eq!(outcome["kind"], "answered", "{target}: {outcome}");
        assert_eq!(exit, Some(0), "{target}");
        assert_eq!(
            json!(calls(&outcome)),
            expected["calls"],
            "{target}: exact call places and targets"
        );
        assert_eq!(outcome["value"]["provider"]["name"], "rust-analyzer");
    }
}

#[test]
fn the_callees_of_each_rust_symbol_match_the_construct_key() {
    let root = make_fixture("rust-constructs");
    let key = key();
    assert_keyed_calls(
        root.path(),
        key["uses"].as_object().expect("the keyed questions"),
    );
}

#[test]
fn the_implementations_of_a_rust_trait_member_match_the_construct_key() {
    let root = make_fixture("rust-constructs");
    let key = key();
    for (target, expected) in key["implementations"]
        .as_object()
        .expect("the keyed members")
    {
        let expected: Vec<&str> = list(expected).iter().map(text).collect();
        let (exit, answer) = ask(root.path(), "refs", target);
        assert_eq!(exit, Some(0), "{target}: {answer}");
        assert_implementations(target, &answer, &expected);
    }
}

/// A copy of the fixture with `edit` applied to `src/lib.rs`.
fn edited(edit: impl FnOnce(String) -> String) -> tempfile::TempDir {
    let root = make_fixture("rust-constructs");
    let file = root.path().join("src/lib.rs");
    let text = std::fs::read_to_string(&file).expect("the library of the fixture");
    std::fs::write(&file, edit(text)).expect("write the edited library");
    root
}

#[test]
fn uses_covers_both_branches_of_an_if_expression_in_macro_arguments() {
    let root = edited(|_| {
        "fn helper(value: u32) -> u32 { value }\n\n\
         pub fn caller(o: Option<u32>) -> String { format!(\"{}\", if o.is_some() { helper(1) } else { helper(2) }) }\n"
            .to_owned()
    });
    let (exit, outcome) = ask(root.path(), "uses", "src/lib.rs#caller");
    assert_eq!(exit, Some(0), "{outcome}");
    assert_eq!(outcome["kind"], "answered");
    let helper_calls: Vec<_> = calls(&outcome)
        .into_iter()
        .filter(|call| call["spelling"] == "helper")
        .map(|call| call["declarations"].clone())
        .collect();
    assert_eq!(helper_calls, vec![json!(["src/lib.rs:1:4"]); 2]);
}

#[test]
fn a_name_that_the_server_cannot_define_ends_incomplete_and_names_its_place() {
    // Line 12 of the key is `let circle = ...`; the planted call is line 12 after the insertion.
    let root = edited(|text| {
        text.replace(
            "    let circle = Circle { radius: side };\n",
            "    let circle = Circle { radius: side };\n    let _ = defined_nowhere(side);\n",
        )
    });
    let (exit, outcome) = ask(root.path(), "uses", "src/lib.rs#run_pipeline");
    assert_eq!(outcome["kind"], "incomplete", "{outcome}");
    assert_eq!(exit, Some(2));
    assert_eq!(
        outcome["coverage"]["gaps"],
        json!([{
            "kind": "no_verdict",
            "file": "src/lib.rs",
            "at": [{ "line": 13, "column": 13 }],
            "reason": "the provider gave no definition for this identifier"
        }])
    );
    // What the server could define is still listed: the planted name is the only hole.
    assert_eq!(calls(&outcome).len(), 12);
}

#[test]
fn a_source_file_that_cannot_be_read_ends_incomplete_and_names_the_file() {
    let root = make_fixture("rust-constructs");
    std::fs::write(root.path().join("src/unreadable.rs"), [0xff_u8, 0xfe, 0x00]).expect("write");
    let (exit, outcome) = ask(root.path(), "uses", "src/lib.rs#leaf");
    assert_eq!(outcome["kind"], "incomplete", "{outcome}");
    assert_eq!(exit, Some(2));
    let gaps = list(&outcome["coverage"]["gaps"]);
    assert!(
        gaps.iter()
            .any(|gap| gap["kind"] == "unreadable_file" && gap["file"] == "src/unreadable.rs"),
        "{gaps:?}"
    );
}

#[test]
fn the_next_of_a_rust_answer_obtains_the_declaration_it_names() {
    use std::io::Write as _;
    use std::process::Stdio;

    use crate::asking::path_with_tsrs;

    const SOURCE: &str = "/// Calls nothing.\npub fn leaf(value: u32) -> u32 {\n    value\n}";
    let root = make_fixture("rust-constructs");
    for operation in ["refs", "uses"] {
        let (_, outcome) = ask(root.path(), operation, "src/lib.rs#leaf");
        assert!(
            !outcome.to_string().contains(SOURCE),
            "{operation}: the source must be absent before the next call"
        );
        let next = &outcome["value"]["next"];
        assert_eq!(
            next["command"],
            json!(["code-belt", "show", "--request", "-", "--json"])
        );
        let mut child = crate::asking::command()
            .args(list(&next["command"]).iter().skip(1).map(text))
            .current_dir(root.path())
            .env("PATH", path_with_tsrs())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("run the next call");
        writeln!(
            child.stdin.take().expect("its input"),
            "{}",
            next["request"]
        )
        .expect("send the request");
        let shown = child.wait_with_output().expect("the next call ends");
        assert_eq!(shown.status.code(), Some(0), "{operation}: {shown:?}");
        let shown: Value = serde_json::from_slice(&shown.stdout).expect("one outcome");
        assert_eq!(
            text(&shown["value"]["symbol"]["declarations"][0]["source"]),
            SOURCE,
            "{operation}: the next call obtains the source that the answer left out"
        );
    }
}

/// The hand-checked key of the sibling-initializer fixture: `run` and `step_two` are asked, and
/// the calls of the constant `LIMIT` and of the static `SEED` belong to neither.
fn sibling_key() -> Value {
    let path = workspace_root().join("tools/code/tests/fixtures/rust-sibling-initializer/key.json");
    serde_json::from_slice(&std::fs::read(path).expect("the sibling-initializer key")).expect("the key is JSON")
}

#[test]
fn the_calls_of_a_function_exclude_the_calls_of_its_sibling_initializers() {
    let root = make_fixture("rust-sibling-initializer");
    let key = sibling_key();
    assert_keyed_calls(
        root.path(),
        key["uses"].as_object().expect("the keyed questions"),
    );
}

#[test]
fn caller_and_callee_snapshots_cover_sources_that_spell_neither_name() {
    let root = edited(|_| "pub fn score() {}\npub fn bill() { score() }\n".to_owned());
    let other = root.path().join("src/other.rs");
    std::fs::write(&other, "fn untouched() {}\n").expect("unrelated source");
    let snapshot = |operation, symbol| {
        let (exit, outcome) = ask(root.path(), operation, symbol);
        assert_eq!(exit, Some(0), "{outcome}");
        text(&outcome["value"]["snapshot"]).to_owned()
    };
    let before = snapshot("refs", "src/lib.rs#score");
    assert_eq!(before, snapshot("uses", "src/lib.rs#bill"));
    std::fs::write(other, "fn changed() {}\n").expect("change the unrelated source");
    assert_ne!(before, snapshot("refs", "src/lib.rs#score"));
}
