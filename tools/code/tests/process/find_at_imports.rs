//! `code-belt find --at` on an import binding. An import that the provider stops at, because the module
//! does not resolve, is no declaration: the place is incomplete, with no definition, and its one gap
//! names the module. An import that resolves answers the declaration in the other module. Each test
//! runs the built executable on a copy of the `unresolved-import` fixture, with the language server
//! that the repository pins.

use serde_json::{Value, json};

use super::{answer, answered};
use crate::asking::code;
use crate::keys::make_fixture;

/// The places of `use-unresolved.ts` where each unresolved import is called.
const NAMED: &str = "src/use-unresolved.ts:6:18";
const DEFAULT: &str = "src/use-unresolved.ts:7:18";
const NAMESPACE: &str = "src/use-unresolved.ts:8:18";
const RENAMED: &str = "src/use-unresolved.ts:9:18";

/// The place of `use-resolved.ts` where `greet`, imported from `./core`, is called.
const RESOLVED: &str = "src/use-resolved.ts:3:22";

/// The place of `use-barrel.ts` where `greet`, imported from `./barrel`, is called. The module
/// `./barrel` resolves, but the name that it re-exports does not.
const BARREL: &str = "src/use-barrel.ts:3:18";

/// The answer of a place whose import the provider stopped at: incomplete, with no definition, and
/// one gap that names the file and the module of the import.
fn stopped_at_import(place: &str, module: &str) -> Value {
    let root = make_fixture("unresolved-import");
    let output = code(root.path(), &["find", "--at", place, "--json"]);
    assert_eq!(output.status.code(), Some(2));
    let value = answer(&output);
    assert_eq!(value["kind"], "incomplete", "{value}");
    assert_eq!(value["value"]["kind"], "place", "{value}");
    assert_eq!(value["value"]["definitions"], json!([]), "{value}");
    let gaps = value["coverage"]["gaps"].as_array().expect("the gaps");
    assert_eq!(gaps.len(), 1, "{value}");
    assert_eq!(gaps[0]["kind"], "definition_not_placed", "{value}");
    let asking = place.split(':').next().expect("the file of the place");
    assert_eq!(gaps[0]["file"], asking, "{value}");
    let reason = gaps[0]["reason"].as_str().expect("the reason of the gap");
    let quoted = format!("`{module}`");
    assert!(
        reason.contains(&quoted),
        "the reason names {quoted}: {reason}"
    );
    value
}

#[test]
fn an_unresolved_named_import_is_incomplete_and_names_its_module_in_both_forms() {
    stopped_at_import(NAMED, "@fix/missing");

    let root = make_fixture("unresolved-import");
    let text = code(root.path(), &["find", "--at", NAMED]);
    let text = String::from_utf8_lossy(&text.stdout);
    assert!(text.contains("@fix/missing"), "{text}");
    assert!(text.contains("src/use-unresolved.ts"), "{text}");
}

#[test]
fn an_unresolved_default_import_is_incomplete_and_names_its_module() {
    stopped_at_import(DEFAULT, "@fix/missing/default");
}

#[test]
fn an_unresolved_namespace_import_is_incomplete_and_names_its_module() {
    stopped_at_import(NAMESPACE, "@fix/missing/space");
}

#[test]
fn an_unresolved_renamed_import_is_incomplete_and_names_its_module() {
    stopped_at_import(RENAMED, "@fix/missing/alias");
}

/// A module that resolves can still re-export a name that does not. The gap names the module that
/// the consumer imports from.
#[test]
fn an_import_of_a_barrel_with_a_broken_re_export_is_incomplete_and_names_the_barrel() {
    stopped_at_import(BARREL, "./barrel");
}

/// The fix must not swallow the normal case: the import that resolves still answers the declaration
/// in `core.ts`, and only that one.
#[test]
fn a_resolvable_import_still_answers_the_declaration_in_the_other_module() {
    let root = make_fixture("unresolved-import");
    let value = answered(&code(root.path(), &["find", "--at", RESOLVED, "--json"]));
    let definitions = &value["value"]["definitions"];
    assert_eq!(definitions.as_array().map(Vec::len), Some(1), "{value}");
    assert_eq!(definitions[0]["kind"], "workspace", "{value}");
    assert_eq!(definitions[0]["found"]["name"], json!(["greet"]), "{value}");
    let file = &definitions[0]["found"]["declaration"]["span"]["file"];
    assert_eq!(file, "src/core.ts", "{value}");
}
