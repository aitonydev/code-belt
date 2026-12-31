//! The refusals of `change replace`. Each one names its reason, exits with the refusal code, and
//! leaves every byte of the fixture and every receipt as they were.

use std::path::Path;

use serde_json::Value;

use super::replace::replace;
use super::{digests, receipts};
use crate::asking::list;
use crate::keys::make_fixture;

/// Asks `change replace` with `new_text`, and checks that the refusal wrote nothing. Returns the
/// refusal of the answer.
fn refused(root: &Path, state: &Path, symbol: &str, new_text: &[u8]) -> Value {
    let before = digests(root);
    let (code, answer) = replace(root, state, symbol, new_text, true);
    assert_eq!(code, Some(3), "{answer}");
    assert_eq!(
        digests(root),
        before,
        "a refused replacement writes nothing"
    );
    assert!(
        !receipts(state).exists(),
        "a refused replacement keeps no receipt"
    );
    answer
}

/// Appends a declaration to `src/lib.rs` of the fixture, so that a test has a case to refuse.
fn append_to_lib(root: &Path, declaration: &str) {
    let lib = root.join("src/lib.rs");
    let mut source = std::fs::read_to_string(&lib).expect("the source");
    source.push_str(declaration);
    std::fs::write(&lib, source).expect("the declaration");
}

/// The reason of a refusal of the change itself.
fn why(answer: &Value) -> &Value {
    &answer["refusal"]["why"]
}

#[test]
fn an_empty_text_is_refused_by_name() {
    let root = make_fixture("rust");
    let state = tempfile::tempdir().expect("a state folder");
    let answer = refused(root.path(), state.path(), "src/lib.rs#helper", b"");
    assert_eq!(why(&answer)["kind"], "replacement_empty", "{answer}");
}

#[test]
fn a_white_space_only_text_is_refused_as_empty() {
    let root = make_fixture("rust");
    let state = tempfile::tempdir().expect("a state folder");
    let answer = refused(root.path(), state.path(), "src/lib.rs#helper", b" \n\t\n");
    assert_eq!(why(&answer)["kind"], "replacement_empty", "{answer}");
}

#[test]
fn a_text_that_does_not_parse_is_refused_by_name() {
    let root = make_fixture("rust");
    let state = tempfile::tempdir().expect("a state folder");
    let answer = refused(
        root.path(),
        state.path(),
        "src/lib.rs#helper",
        b"fn helper( {",
    );
    assert_eq!(why(&answer)["kind"], "replacement_not_parsed", "{answer}");
}

#[test]
fn a_text_with_two_declarations_is_refused_and_names_both() {
    let root = make_fixture("rust");
    let state = tempfile::tempdir().expect("a state folder");
    let text = b"fn helper() -> u32 { 1 }\nfn other() -> u32 { 2 }";
    let answer = refused(root.path(), state.path(), "src/lib.rs#helper", text);
    assert_eq!(why(&answer)["kind"], "replacement_declarations", "{answer}");
    let declared: Vec<&str> = list(&why(&answer)["declared"])
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert_eq!(declared, ["helper", "other"], "{answer}");
}

#[test]
fn a_text_with_no_declaration_is_refused_and_names_none() {
    let root = make_fixture("rust");
    let state = tempfile::tempdir().expect("a state folder");
    let answer = refused(
        root.path(),
        state.path(),
        "src/lib.rs#helper",
        b"use std::fmt;",
    );
    assert_eq!(why(&answer)["kind"], "replacement_declarations", "{answer}");
    assert!(list(&why(&answer)["declared"]).is_empty(), "{answer}");
}

#[test]
fn a_text_that_is_not_utf8_is_refused_as_not_read() {
    let root = make_fixture("rust");
    let state = tempfile::tempdir().expect("a state folder");
    let answer = refused(
        root.path(),
        state.path(),
        "src/lib.rs#helper",
        &[0xff, 0xfe],
    );
    assert_eq!(why(&answer)["kind"], "replacement_not_read", "{answer}");
}

#[test]
fn a_symbol_that_is_not_declared_is_refused_by_name() {
    let root = make_fixture("rust");
    let state = tempfile::tempdir().expect("a state folder");
    let answer = refused(
        root.path(),
        state.path(),
        "src/lib.rs#nothing_here",
        b"fn x() {}",
    );
    assert_eq!(answer["refusal"]["kind"], "symbol_not_found", "{answer}");
}

#[test]
fn a_local_declaration_with_no_node_of_its_own_is_refused() {
    let root = make_fixture("rust");
    let state = tempfile::tempdir().expect("a state folder");
    append_to_lib(root.path(), "fn outer() {\n    fn inner() {}\n}\n");
    let answer = refused(
        root.path(),
        state.path(),
        "src/lib.rs#inner",
        b"fn inner() {}",
    );
    assert_eq!(why(&answer)["kind"], "target_not_outlined", "{answer}");
}

#[test]
fn two_functions_of_one_name_in_a_file_are_refused_as_show_refuses_them() {
    let root = make_fixture("rust");
    let state = tempfile::tempdir().expect("a state folder");
    append_to_lib(root.path(), "fn helper(side: u32) -> u32 {\n    side\n}\n");
    let answer = refused(
        root.path(),
        state.path(),
        "src/lib.rs#helper",
        b"fn helper() {}",
    );
    assert_eq!(answer["refusal"]["kind"], "target_ambiguous", "{answer}");
    assert_eq!(
        list(&answer["refusal"]["declarations"]).len(),
        2,
        "{answer}"
    );
}

/// The new text parses on its own, but its trailing line comment takes the closing brace of the
/// module in which the old declaration sat, so the file does not parse with it in place.
#[test]
fn a_replacement_that_leaves_the_file_unparsed_is_refused_and_writes_nothing() {
    let root = make_fixture("rust");
    let state = tempfile::tempdir().expect("a state folder");
    append_to_lib(
        root.path(),
        "pub mod inner { pub fn wrapped() -> u32 { 1 } }\n",
    );
    let answer = refused(
        root.path(),
        state.path(),
        "src/lib.rs#wrapped",
        b"fn wrapped() -> u32 { 2 } // kept",
    );
    assert_eq!(why(&answer)["kind"], "replacement_not_parsed", "{answer}");
    assert_eq!(
        why(&answer)["reason"],
        "the file does not parse with the new text in its place",
        "{answer}"
    );
}

#[test]
fn the_places_of_one_overloaded_symbol_are_refused_together_and_each_is_named() {
    let root = crate::keys::workspace(
        &[(
            "src/api.ts",
            "export function f(a: string): void;\nexport function f(a: unknown) {}\n",
        )],
        true,
    );
    let state = tempfile::tempdir().expect("a state folder");
    let file = root.path().join("src/api.ts");
    let before = std::fs::read(&file).expect("the source");
    let (code, answer) = replace(
        root.path(),
        state.path(),
        "src/api.ts#f",
        b"export function f() {}",
        true,
    );
    assert_eq!(code, Some(3), "{answer}");
    assert_eq!(why(&answer)["kind"], "target_spans_several", "{answer}");
    assert_eq!(list(&why(&answer)["declarations"]).len(), 2, "{answer}");
    assert_eq!(
        std::fs::read(&file).expect("the source"),
        before,
        "a refused replacement writes nothing"
    );
    assert!(
        !receipts(state.path()).exists(),
        "a refused replacement keeps no receipt"
    );
}
