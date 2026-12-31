//! `code-belt find --at` on the executable: the answer as JSON and as text, the command line that refuses
//! the two forms together and neither, a server that cannot start, a definition that cannot be read
//! and a definition in a package. Of the tier process: each test runs the built executable in a
//! folder of its own, with the language server that the repository pins.

use std::process::Output;

use serde_json::{Value, json};

use crate::asking::code;
use crate::keys::{make_fixture, workspace};

#[path = "find_at_imports.rs"]
mod imports;

fn answer(output: &Output) -> Value {
    serde_json::from_slice(&output.stdout).expect("the answer is JSON")
}

/// The value of a call that must answer: it exits with 0, and its answer is an answered one.
fn answered(output: &Output) -> Value {
    assert_eq!(output.status.code(), Some(0));
    let value = answer(output);
    assert_eq!(value["kind"], "answered");
    value
}

/// The place of `use-named.ts` where `greet` is called: the declaration in `named.ts`.
const CALL: &str = "packages/app/src/use-named.ts:4:10";

#[test]
fn an_invalid_component_bundle_path_is_refused_before_a_missing_runtime() {
    let root = workspace(
        &[(
            "component.svelte",
            "<script>\nlet value = 1;\nvalue;\n</script>\n",
        )],
        false,
    );
    let empty = tempfile::tempdir().expect("no pinned Node runtime");
    let output = crate::asking::command()
        .current_dir(root.path())
        .env("XDG_DATA_HOME", empty.path())
        .env("CODE_BELT_SVELTE_SERVER_DIR", "relative-bundle")
        .args(["find", "--at", "component.svelte:3:1", "--json"])
        .output()
        .expect("validate bundle before resolving Node");
    assert_eq!(output.status.code(), Some(3), "{output:?}");
    let value = answer(&output);
    assert_eq!(value["refusal"]["kind"], "provider_failed");
    assert!(
        value["refusal"]["detail"]
            .as_str()
            .expect("cause")
            .contains("CODE_BELT_SVELTE_SERVER_DIR must be an absolute path")
    );
}

#[test]
fn find_at_answers_the_declaration_as_json_and_as_text() {
    let root = make_fixture("typescript");
    let value = answered(&code(root.path(), &["find", "--at", CALL, "--json"]));
    assert_eq!(value["value"]["kind"], "place");
    let definitions = value["value"]["definitions"]
        .as_array()
        .expect("the definitions of the place");
    assert_eq!(definitions.len(), 1);
    assert_eq!(definitions[0]["kind"], "workspace");
    assert_eq!(definitions[0]["found"]["name"], json!(["greet"]));
    assert_eq!(
        definitions[0]["found"]["declaration"]["span"]["file"],
        "packages/core/src/named.ts"
    );

    let text = code(root.path(), &["find", "--at", CALL]);
    assert_eq!(text.status.code(), Some(0));
    let text = String::from_utf8_lossy(&text.stdout);
    assert!(
        text.starts_with("answered: 1 definition · 1 place examined\n"),
        "{text}"
    );
    assert!(
        text.contains("  packages/core/src/named.ts#greet  exported function"),
        "{text}"
    );
}

/// The command line takes a name or a place, and exactly one of them: neither and both are usage
/// errors, and a place with a zero line is one too.
#[test]
fn find_takes_exactly_one_of_a_name_and_a_place() {
    let root = make_fixture("typescript");
    assert_eq!(code(root.path(), &["find"]).status.code(), Some(64));
    assert_eq!(
        code(root.path(), &["find", "greet", "--at", CALL])
            .status
            .code(),
        Some(64)
    );
    assert_eq!(
        code(
            root.path(),
            &["find", "--at", "packages/app/src/use-named.ts:0:4"]
        )
        .status
        .code(),
        Some(64)
    );
}

/// A server that cannot start is unavailable, and says what installs it. The search path is a
/// folder with no program, so the pinned server is not found.
#[test]
fn find_at_without_its_language_server_is_unavailable_with_the_install_command() {
    let root = make_fixture("typescript");
    let empty = tempfile::tempdir().expect("a folder with no program");
    let output = crate::asking::command()
        .args(["find", "--at", CALL, "--json", "--workspace"])
        .arg(root.path())
        .env("PATH", empty.path())
        .output()
        .expect("run code");
    assert_eq!(output.status.code(), Some(4));
    let value = answer(&output);
    assert_eq!(value["kind"], "unavailable");
    assert_eq!(
        value["missing"]["what"],
        "the tsrs TypeScript language server"
    );
    assert!(
        value["missing"]["getItWith"]
            .as_str()
            .is_some_and(|command| command.contains("tsrs@7.1.0")),
        "{value}"
    );
}

/// A definition in a file that cannot be parsed is an evidence gap: the answer is incomplete, with
/// no definition in it, and the gap names the file.
#[test]
fn a_definition_that_cannot_be_read_is_incomplete_on_the_wire() {
    let root = workspace(
        &[
            ("src/bad.ts", "export function wanted(((\n"),
            ("src/use.ts", "import { wanted } from './bad';\nwanted();\n"),
        ],
        false,
    );
    let output = code(root.path(), &["find", "--at", "src/use.ts:2:1", "--json"]);
    assert_eq!(output.status.code(), Some(2));
    let value = answer(&output);
    assert_eq!(value["kind"], "incomplete");
    assert_eq!(value["value"]["definitions"], json!([]));
    assert_eq!(value["coverage"]["gaps"][0]["kind"], "unreadable_file");
    assert_eq!(value["coverage"]["gaps"][0]["file"], "src/bad.ts");
}

/// A definition in a package of `node_modules` is named by its path and its origin, in both forms.
#[test]
fn a_definition_in_a_package_is_named_by_its_path_in_both_forms() {
    let root = workspace(
        &[
            (
                "node_modules/ext/package.json",
                r#"{ "name": "ext", "types": "index.d.ts" }"#,
            ),
            (
                "node_modules/ext/index.d.ts",
                "export declare function ext(): void;\n",
            ),
            ("src/use.ts", "import { ext } from 'ext';\next();\n"),
        ],
        false,
    );
    let value = answered(&code(
        root.path(),
        &["find", "--at", "src/use.ts:2:1", "--json"],
    ));
    assert_eq!(value["value"]["definitions"][0]["kind"], "outside");
    assert_eq!(
        value["value"]["definitions"][0]["path"],
        "node_modules/ext/index.d.ts"
    );
    assert_eq!(
        value["value"]["definitions"][0]["origin"]["program"]["name"],
        "tsrs"
    );

    let text = code(root.path(), &["find", "--at", "src/use.ts:2:1"]);
    let text = String::from_utf8_lossy(&text.stdout);
    assert!(
        text.contains("  node_modules/ext/index.d.ts  outside the workspace · language provider (tsrs 7.1.2)"),
        "{text}"
    );
}

#[test]
fn find_at_follows_a_literal_property_key_but_refuses_an_unbound_string() {
    let root = workspace(
        &[(
            "src/key.ts",
            "class Box { get value() { return 1; } }\nconst box = new Box();\nbox['value'];\nbox[`value`];\nconst label = 'value';\n",
        )],
        false,
    );
    for at in [
        "src/key.ts:3:5",
        "src/key.ts:3:6",
        "src/key.ts:4:5",
        "src/key.ts:4:6",
    ] {
        let output = code(root.path(), &["find", "--at", at, "--json"]);
        let found = answered(&output);
        let definitions = crate::asking::list(&found["value"]["definitions"]);
        assert_eq!(definitions.len(), 1, "{found}");
        assert_eq!(
            definitions[0]["found"]["name"],
            json!(["Box", "value"]),
            "{found}"
        );
        assert_eq!(
            definitions[0]["found"]["declaration"]["span"]["start"],
            json!({"line": 1, "column": 17}),
            "{found}"
        );
    }
    for at in ["src/key.ts:5:15", "src/key.ts:5:16"] {
        let refused = code(root.path(), &["find", "--at", at, "--json"]);
        assert_eq!(refused.status.code(), Some(3), "{refused:?}");
        assert_eq!(answer(&refused)["refusal"]["kind"], "no_identifier_at");
    }
}
