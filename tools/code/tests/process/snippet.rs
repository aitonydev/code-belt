//! `show` of a snippet through the built executable. The text comes on standard input, or in the
//! request, and it is outlined in its language with no file read and no language server started.
//! Each refusal names what it refused.

use std::io::Write;
use std::process::{Output, Stdio};

use serde_json::{Value, json};

use crate::no_provider::ask_without_a_provider;

/// The folder that holds no program: a snippet must answer with no language server on the path.
fn empty_folder() -> tempfile::TempDir {
    tempfile::tempdir().expect("an empty folder")
}

/// One `show` whose arguments end with the snippet on standard input.
fn show_stdin(arguments: &[&str], text: &str) -> Output {
    let root = empty_folder();
    let mut child = crate::asking::command()
        .args(arguments)
        .arg("--workspace")
        .arg(root.path())
        .env("PATH", root.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("start code");
    child
        .stdin
        .take()
        .expect("standard input")
        .write_all(text.as_bytes())
        .expect("write the snippet");
    child.wait_with_output().expect("code answers")
}

/// One `show` of a request that standard input gives, as `code-belt show --request -` reads it.
fn show_request(request: &Value) -> Output {
    let root = empty_folder();
    ask_without_a_provider(&["show"], request, root.path())
}

fn outcome(output: &Output) -> Value {
    serde_json::from_slice(&output.stdout).expect("one outcome as JSON")
}

fn refusal_kind(reply: &Value) -> &str {
    assert_eq!(reply["kind"], "refused", "{reply}");
    reply["refusal"]["kind"].as_str().unwrap_or_default()
}

#[test]
fn a_rust_snippet_is_outlined_from_standard_input_with_no_file_and_no_server() {
    let output = show_stdin(
        &["show", "--stdin", "--language", "rust", "--json"],
        "fn a() {}\nfn b() {}\n",
    );
    assert!(output.status.success(), "{output:?}");
    let reply = outcome(&output);
    assert_eq!(reply["kind"], "answered", "{reply}");
    assert_eq!(reply["value"]["kind"], "snippet", "{reply}");
    assert_eq!(reply["value"]["outline"]["language"], "rust", "{reply}");
    let declarations = reply["value"]["outline"]["declarations"]
        .as_array()
        .expect("the declarations of the snippet");
    let named: Vec<(&str, &str, u64)> = declarations
        .iter()
        .map(|item| {
            (
                item["name"][0].as_str().unwrap_or_default(),
                item["kind"].as_str().unwrap_or_default(),
                item["lines"]["first"].as_u64().unwrap_or_default(),
            )
        })
        .collect();
    assert_eq!(
        named,
        [("a", "function", 1), ("b", "function", 2)],
        "{reply}"
    );
}

#[test]
fn a_typescript_snippet_names_its_exported_declaration() {
    let output = show_stdin(
        &["show", "--stdin", "--language", "typescript", "--json"],
        "export function greet() {}\nconst hidden = 1;\n",
    );
    let reply = outcome(&output);
    assert_eq!(reply["kind"], "answered", "{reply}");
    let declarations = reply["value"]["outline"]["declarations"]
        .as_array()
        .expect("the declarations of the snippet");
    let exports: Vec<(&str, Option<bool>)> = declarations
        .iter()
        .map(|item| {
            (
                item["name"][0].as_str().unwrap_or_default(),
                item["exported"].as_bool(),
            )
        })
        .collect();
    assert_eq!(
        exports,
        [("greet", Some(true)), ("hidden", Some(false))],
        "{reply}"
    );
}

#[test]
fn a_snippet_with_no_text_is_refused_by_name() {
    let reply = outcome(&show_request(
        &json!({"target": {"kind": "snippet", "language": "rust"}}),
    ));
    assert_eq!(refusal_kind(&reply), "snippet_text_required", "{reply}");
}

#[test]
fn text_with_a_file_target_is_refused_by_name() {
    let reply = outcome(&show_request(&json!({
        "target": {"kind": "file", "file": "src/a.rs"},
        "text": "fn a() {}"
    })));
    assert_eq!(refusal_kind(&reply), "text_needs_snippet", "{reply}");
}

#[test]
fn a_target_that_show_does_not_answer_is_refused_by_name() {
    let reply = outcome(&show_request(&json!({
        "target": {"kind": "anchor", "file": "docs/a.md", "anchor": "sessions"}
    })));
    assert_eq!(refusal_kind(&reply), "show_target_not_supported", "{reply}");
    assert_eq!(reply["refusal"]["selector"]["kind"], "anchor", "{reply}");
}

#[test]
fn an_unknown_language_is_refused_and_names_the_known_languages() {
    let output = show_stdin(
        &["show", "--stdin", "--language", "cobol", "--json"],
        "IDENTIFICATION DIVISION.\n",
    );
    let reply = outcome(&output);
    assert_eq!(refusal_kind(&reply), "unknown_language", "{reply}");
    assert_eq!(reply["refusal"]["language"], "cobol", "{reply}");
    let known: Vec<&str> = reply["refusal"]["known"]
        .as_array()
        .expect("the known languages")
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert_eq!(
        known,
        [
            "typescript",
            "javascript",
            "rust",
            "python",
            "go",
            "java",
            "ruby",
            "bash",
            "html",
            "css",
            "sql",
            "json",
            "yaml",
            "markdown"
        ],
        "{reply}"
    );
}

#[test]
fn a_snippet_longer_than_show_reads_is_refused_by_its_size() {
    let longer = "a".repeat((1 << 20) + 1);
    let output = show_stdin(
        &["show", "--stdin", "--language", "rust", "--json"],
        &longer,
    );
    let reply = outcome(&output);
    assert_eq!(refusal_kind(&reply), "snippet_too_large", "{reply}");
}

#[test]
fn a_snippet_that_does_not_parse_is_refused_by_name_with_its_reason() {
    let output = show_stdin(
        &["show", "--stdin", "--language", "rust", "--json"],
        "fn a( {\n",
    );
    let reply = outcome(&output);
    assert_eq!(refusal_kind(&reply), "snippet_not_read", "{reply}");
    assert_eq!(reply["refusal"]["language"], "rust", "{reply}");
    assert_eq!(
        reply["refusal"]["reason"], "the snippet could not be parsed",
        "{reply}"
    );
}
