//! `reach --symbol` when the answer is refused or incomplete, and when a file is not reached.

use serde_json::{Value, json};

use crate::asking::list;
use crate::graph::answer;
use crate::keys::{make_fixture, workspace};
use crate::reach_reads::reached_at_depth;

#[test]
fn direct_reach_keeps_compiler_related_declarations_but_not_lookalikes() {
    let root = workspace(
        &[
            (
                "src/base.ts",
                "export interface Route { match(path: string): boolean }\n",
            ),
            (
                "src/left.ts",
                "import type { Route } from './base';\nexport class Left implements Route { match(path: string) { return path.length > 1 } }\n",
            ),
            (
                "src/right.ts",
                "import type { Route } from './base';\nexport class Right implements Route { match(path: string) { return path.length > 2 } }\n",
            ),
            ("src/unrelated.ts", "export class Other { match() {} }\n"),
            ("src/reexport.ts", "export { Right } from './right';\n"),
        ],
        false,
    );
    let found = answer(
        root.path(),
        &[
            "reach",
            "--symbol",
            "src/left.ts#Left.match",
            "--depth",
            "direct",
            "--json",
        ],
        0,
    );
    assert_eq!(
        reached_at_depth(&found),
        [("src/base.ts", 1), ("src/right.ts", 1)]
    );
    assert_eq!(
        found["value"]["reached"][0]["via"]["at"]["start"]["line"],
        1
    );
    assert_eq!(
        found["value"]["reached"][1]["via"]["at"]["start"]["line"],
        2
    );
}

#[test]
fn reach_refuses_a_symbol_that_the_file_does_not_declare_by_name() {
    let root = make_fixture("typescript");
    let found = answer(
        root.path(),
        &[
            "reach",
            "--symbol",
            "packages/core/src/named.ts#nope",
            "--json",
        ],
        3,
    );
    assert_eq!(found["kind"], "refused");
    assert_eq!(
        found["refusal"],
        json!({"kind": "symbol_not_found", "file": "packages/core/src/named.ts", "name": ["nope"]})
    );
}

/// A `.vue` file holds the name, and no provider reads it: the references cannot say whether it
/// refers to `greet`. The reach names that gap and is incomplete, and it still names the change.
#[test]
fn reach_of_a_symbol_is_incomplete_when_its_references_are() {
    let root = workspace(
        &[
            ("src/greet.ts", "export function greet() { return 1; }\n"),
            ("src/view.vue", "<script>\ngreet();\n</script>\n"),
        ],
        false,
    );
    let found = answer(
        root.path(),
        &["reach", "--symbol", "src/greet.ts#greet", "--json"],
        2,
    );
    assert_eq!(found["kind"], "incomplete");
    assert_eq!(found["value"]["changed"][0]["name"], json!(["greet"]));
    assert_eq!(
        found["coverage"]["gaps"],
        json!([{"kind": "unread_language", "file": "src/view.vue", "language": "vue"}])
    );
}

/// `lib.rs` refers to `shapes::area` at line 13, column 25, by a path with no `use` of `area`, so
/// the file is reached by that place. Nothing else in the crate depends on `lib.rs`.
#[test]
fn reach_of_a_rust_symbol_names_the_file_that_refers_to_it() {
    let root = make_fixture("rust-constructs");
    let found = answer(
        root.path(),
        &["reach", "--symbol", "src/shapes.rs#area", "--json"],
        0,
    );
    assert_eq!(found["kind"], "answered");
    assert_eq!(
        found["value"]["changed"][0]["declaration"]["span"]["start"],
        json!({"line": 2, "column": 8})
    );
    assert_eq!(reached_at_depth(&found), [("src/lib.rs", 1)]);
    assert_eq!(
        found["value"]["reached"][0]["via"]["at"]["start"],
        json!({"line": 13, "column": 25})
    );
    assert_eq!(found["value"]["tests"], json!([]));
    let closure = &found["value"]["closure"];
    assert_eq!(closure["configuration"]["cargoFeatures"], "all");
    assert_eq!(closure["snapshot"], found["value"]["snapshot"]);
    assert_eq!(list(&closure["partitions"]).len(), 1);
}

#[test]
fn an_opaque_process_test_cannot_disappear_from_rust_reach_coverage() {
    let root = workspace(
        &[
            (
                "Cargo.toml",
                "[package]\nname = \"process-inventory\"\nversion = \"0.0.0\"\nedition = \"2024\"\n",
            ),
            ("src/main.rs", "fn main() {}\n"),
            (
                "tests/launch.rs",
                "#[test]\nfn launches() {\n  let program = std::env::var_os(\"TEST_PROGRAM\").unwrap();\n  std::process::Command::new(program).status().unwrap();\n}\n",
            ),
        ],
        true,
    );
    let found = answer(
        root.path(),
        &["reach", "--file", "src/main.rs", "--json"],
        2,
    );
    assert!(found["value"]["closure"].is_null(), "{found}");
    assert!(
        list(&found["coverage"]["gaps"]).iter().any(|gap| {
            gap["file"] == "tests/launch.rs"
                && gap["reason"]
                    .as_str()
                    .is_some_and(|reason| reason.contains("launch"))
        }),
        "{found}"
    );
}

#[test]
fn a_pending_module_expansion_cannot_exclude_its_candidate_source() {
    let root = workspace(
        &[
            (
                "Cargo.toml",
                "[package]\nname = \"expanded-test\"\nversion = \"0.0.0\"\nedition = \"2024\"\n",
            ),
            ("src/lib.rs", "pub fn item() {}\n"),
            (
                "tests/suite.rs",
                "macro_rules! suite { () => { #[path = \"nested/checks.rs\"] mod checks; } }\nsuite!();\n",
            ),
            (
                "tests/nested/checks.rs",
                "#[test]\nfn checks() { expanded_test::item(); }\n",
            ),
        ],
        true,
    );
    let found = answer(root.path(), &["reach", "--file", "src/lib.rs", "--json"], 2);
    assert!(
        list(&found["coverage"]["gaps"])
            .iter()
            .any(|gap| gap["file"] == "tests/suite.rs" && gap["at"][0]["line"] == 2),
        "{found}"
    );
    let left_out = found["value"]["leftOut"].as_array().into_iter().flatten();
    assert!(
        !left_out
            .into_iter()
            .any(|entry| entry["file"] == "tests/nested/checks.rs"),
        "{found}"
    );
}

/// `use-other.ts` imports the declaring file, but for `other`, not for `greet`. It depends on the
/// file and not on the symbol, so the change does not reach it, in either depth.
#[test]
fn a_file_that_imports_the_declaring_file_without_the_symbol_is_not_reached() {
    let root = workspace(
        &[
            (
                "src/greet.ts",
                "export function greet() { return 1; }\nexport function other() { return 2; }\n",
            ),
            (
                "src/use-other.ts",
                "import { other } from './greet';\nother();\n",
            ),
            (
                "src/use-greet.ts",
                "import { greet } from './greet';\ngreet();\n",
            ),
        ],
        false,
    );
    let found = answer(
        root.path(),
        &["reach", "--symbol", "src/greet.ts#greet", "--json"],
        0,
    );
    assert_eq!(reached_at_depth(&found), [("src/use-greet.ts", 1)]);
}

/// Two different local symbols share the name `sameLocal`. Code Belt never picks one: the reach is
/// refused by name with both places, as `refs` refuses it, and a line selects the one that is
/// meant.
#[test]
fn reach_refuses_an_ambiguous_name_and_a_line_selects_one() {
    let root = workspace(
        &[(
            "src/two.ts",
            "export function first(): number {\n  const sameLocal = 1;\n  return sameLocal;\n}\nexport function second(): number {\n  const sameLocal = 2;\n  return sameLocal + sameLocal;\n}\n",
        )],
        false,
    );
    let refused = answer(
        root.path(),
        &["reach", "--symbol", "src/two.ts#sameLocal", "--json"],
        3,
    );
    assert_eq!(refused["refusal"]["kind"], "target_ambiguous");
    let starts: Vec<&Value> = list(&refused["refusal"]["declarations"])
        .iter()
        .map(|declaration| &declaration["start"])
        .collect();
    assert_eq!(
        starts,
        [
            &json!({"line": 2, "column": 9}),
            &json!({"line": 6, "column": 9})
        ]
    );
    let selected = answer(
        root.path(),
        &[
            "reach",
            "--symbol",
            "src/two.ts#sameLocal",
            "--line",
            "6",
            "--json",
        ],
        0,
    );
    assert_eq!(selected["kind"], "answered");
    let starts: Vec<&Value> = list(&selected["value"]["changed"])
        .iter()
        .map(|changed| &changed["declaration"]["span"]["start"])
        .collect();
    assert_eq!(starts, [&json!({"line": 6, "column": 9})]);
    assert_eq!(selected["value"]["reached"], json!([]));
}

#[test]
fn direct_symbol_reach_uses_bindings_and_preserves_test_registrations() {
    let root = workspace(
        &[
            ("src/base.ts", "export function render() { return 1 }\n"),
            (
                "src/check.ts",
                "import {test} from 'node:test'; import {render as run} from './base'; test('run', run);\n",
            ),
            ("bench.sh", "echo hello\n"),
            (
                "other.ts",
                "import {different as runOther} from './missing'; runOther();\n",
            ),
            (
                "dynamic.ts",
                "declare const path: string; const {other} = await import(path); other();\n",
            ),
        ],
        false,
    );
    let direct = answer(
        root.path(),
        &[
            "reach",
            "--symbol",
            "src/base.ts#render",
            "--depth",
            "direct",
            "--json",
        ],
        0,
    );
    assert_eq!(reached_at_depth(&direct), [("src/check.ts", 1)]);
    assert_eq!(direct["value"]["tests"], json!(["src/check.ts"]));
    let transitive = answer(
        root.path(),
        &["reach", "--symbol", "src/base.ts#render", "--json"],
        2,
    );
    assert!(
        list(&transitive["coverage"]["gaps"])
            .iter()
            .any(|gap| gap["specifier"] == "./missing"),
        "{transitive}"
    );
}

#[test]
fn an_unresolved_consumer_prevents_an_empty_direct_symbol_expectation() {
    let root = workspace(
        &[
            ("src/base.ts", "export function render() {}\n"),
            (
                "opaque.ts",
                "declare const path: string, key: string; (await import(path))[key]();\n",
            ),
            (
                "escaped.ts",
                r"import { r\u0065nder as run } from './missing'; run();",
            ),
            ("barrel.ts", "export * from './missing';\n"),
            ("src/view.vue", "<script>render()</script>"),
            (
                "unrelated.ts",
                "import * as tools from './missing';\ntools.other();\n",
            ),
        ],
        false,
    );
    let found = answer(
        root.path(),
        &[
            "reach",
            "--symbol",
            "src/base.ts#render",
            "--depth",
            "direct",
            "--expect",
            "none",
            "--json",
        ],
        2,
    );
    let gaps = list(&found["coverage"]["gaps"]);
    for file in ["opaque.ts", "escaped.ts", "barrel.ts", "src/view.vue"] {
        assert!(
            gaps.iter().any(|gap| gap["file"] == file),
            "{file}: {found}"
        );
    }
    assert!(
        !gaps.iter().any(|gap| gap["file"] == "unrelated.ts"),
        "a namespace read only by other names carries no direct use: {found}"
    );
}

#[test]
fn a_renamed_export_remains_a_candidate_in_an_unresolved_consumer() {
    let root = workspace(
        &[
            ("base.ts", "export function render() {}\n"),
            ("index.ts", "export { render as draw } from './base';\n"),
            (
                "consumer.ts",
                "import {draw as paint} from './missing'; paint();\n",
            ),
        ],
        false,
    );
    let found = answer(
        root.path(),
        &[
            "reach",
            "--symbol",
            "base.ts#render",
            "--depth",
            "direct",
            "--json",
        ],
        2,
    );
    assert_eq!(reached_at_depth(&found), [("index.ts", 1)]);
    assert!(
        list(&found["coverage"]["gaps"])
            .iter()
            .any(|gap| gap["file"] == "consumer.ts" && gap["specifier"] == "./missing"),
        "{found}"
    );
}

#[test]
fn direct_rust_reach_checks_module_macros_and_keeps_opaque_sources_open() {
    let root = workspace(
        &[
            (
                "Cargo.toml",
                "[package]\nname = \"expanded\"\nversion = \"0.0.0\"\nedition = \"2024\"\n",
            ),
            ("src/lib.rs", "pub fn item() {}\n"),
            (
                "tests/suite.rs",
                "macro_rules! case { ($n:ident) => { #[test] fn $n() { assert!(true); } } }\ncase!(first);\n#[cfg(any())]\nunknown!();\n#[test] fn uses() { expanded::item(); }\n",
            ),
        ],
        true,
    );
    let args = [
        "reach",
        "--symbol",
        "src/lib.rs#item",
        "--depth",
        "direct",
        "--json",
    ];
    let found = answer(root.path(), &args, 0);
    assert_eq!(reached_at_depth(&found), [("tests/suite.rs", 1)]);
    assert_eq!(found["value"]["tests"], json!(["tests/suite.rs"]));
    assert_eq!(list(&found["value"]["closure"]["partitions"]).len(), 2);
    std::fs::write(
        root.path().join("tests/suite.rs"),
        "macro_rules! suite { () => { #[path = \"missing.rs\"] mod hidden; } }\nsuite!();\n",
    )
    .expect("replace the test fixture");
    let open = answer(root.path(), &args, 2);
    assert!(open["value"]["closure"].is_null());
    assert!(
        list(&open["coverage"]["gaps"])
            .iter()
            .any(|gap| gap["file"] == "tests/suite.rs" && gap["at"][0]["line"] == 2),
        "{open}"
    );
}

#[test]
fn a_missing_rust_import_and_generated_input_cannot_certify_no_direct_callers() {
    let root = workspace(
        &[
            (
                "Cargo.toml",
                "[package]\nname = \"unread\"\nversion = \"0.0.0\"\nedition = \"2024\"\n",
            ),
            (
                "src/lib.rs",
                "pub fn item() {}\nmod consumer;\nmod caller;\n",
            ),
            (
                "src/consumer.rs",
                "use crate::unknown::*;\ninclude!(\"absent.rs\");\n",
            ),
            (
                "src/caller.rs",
                "use crate::elsewhere::*;\npub fn run() { item() }\n",
            ),
        ],
        true,
    );
    let found = answer(
        root.path(),
        &[
            "reach",
            "--symbol",
            "src/lib.rs#item",
            "--depth",
            "direct",
            "--expect",
            "none",
            "--json",
        ],
        2,
    );
    assert!(found["value"]["closure"].is_null());
    let gaps = list(&found["coverage"]["gaps"]);
    let open = |file: &str, line: u64| {
        gaps.iter()
            .any(|gap| gap["file"] == file && gap["at"][0]["line"] == line)
    };
    assert!(
        open("src/consumer.rs", 2),
        "generated input stays open: {found}"
    );
    assert!(
        open("src/caller.rs", 1),
        "an unresolved import in a file that spells the name stays open: {found}"
    );
    assert!(
        !open("src/consumer.rs", 1),
        "an unresolved import in a file that never spells the name cannot carry a direct caller: {found}"
    );
}

#[test]
fn generated_tests_in_a_lookalike_file_do_not_change_direct_test_coverage() {
    let root = workspace(
        &[
            (
                "Cargo.toml",
                "[package]\nname = \"test_roles\"\nversion = \"0.0.0\"\nedition = \"2024\"\n",
            ),
            ("src/lib.rs", "pub mod peer;\npub fn item() {}\n"),
            (
                "src/peer.rs",
                "pub fn item() {}\nmacro_rules! case { ($n:ident) => { #[test] fn $n() {} } }\ncase!(generated);\n",
            ),
        ],
        true,
    );
    let args = [
        "reach",
        "--symbol",
        "src/lib.rs#item",
        "--depth",
        "direct",
        "--json",
    ];
    let found = answer(root.path(), &args, 0);
    assert_eq!(found["value"]["reached"], json!([]));
    assert_eq!(found["value"]["tests"], json!([]));
    std::fs::write(
        root.path().join("src/peer.rs"),
        "pub fn use_item() { crate::item(); }\nmacro_rules! case { ($n:ident) => { #[test] fn $n() {} } }\ncase!(generated);\n",
    )
    .expect("make the test file a caller");
    // The tokens of `case` show that its call makes a test and no source file.
    let reached = answer(root.path(), &args, 0);
    assert_eq!(reached_at_depth(&reached), [("src/peer.rs", 1)]);
    assert_eq!(reached["value"]["tests"], json!(["src/peer.rs"]));
}

/// `tests/suite.rs` runs the built program, and no import joins the two.
#[test]
fn a_test_that_starts_a_program_is_reached_by_each_file_of_that_program() {
    let root = workspace(
        &[
            (
                "Cargo.toml",
                "[package]\nname = \"started\"\nversion = \"0.0.0\"\nedition = \"2024\"\n",
            ),
            ("src/main.rs", "mod part;\nfn main() { part::run(); }\n"),
            ("src/part.rs", "pub fn run() {}\n"),
            (
                "tests/suite.rs",
                "mod common;\n#[test]\nfn runs() { common::program().status().unwrap(); }\n",
            ),
            (
                "tests/common/mod.rs",
                "pub fn program() -> std::process::Command { std::process::Command::new(env!(\"CARGO_BIN_EXE_started\")) }\n",
            ),
            ("tests/other.rs", "#[test]\nfn passes() {}\n"),
        ],
        true,
    );
    let found = answer(
        root.path(),
        &["reach", "--file", "src/part.rs", "--json"],
        2,
    );
    assert_eq!(
        found["value"]["tests"],
        json!(["tests/common/mod.rs", "tests/suite.rs"]),
        "{found}"
    );
    let launch = list(&found["value"]["reached"])
        .iter()
        .find(|reached| reached["via"]["from"]["file"] == "tests/common/mod.rs");
    assert_eq!(
        launch.map(|reached| (&reached["via"]["kind"], &reached["via"]["to"])),
        Some((&json!("launch"), &json!("src/main.rs"))),
        "{found}"
    );
}
