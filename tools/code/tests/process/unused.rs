//! The acceptance of `unused` on the two fixtures, each against a key written by hand: the
//! questions of `spec.json` for TypeScript, and the comments of the Rust fixture.

use std::collections::BTreeSet;

use serde_json::Value;

use crate::asking::{code, list, text};
use crate::graph::answer;
use crate::keys::make_fixture;

#[path = "unused_files.rs"]
mod files;

/// `file#name` of each declaration that an answer of `unused` lists. Shared with the tests of the
/// second method, which compare the same list.
pub(crate) fn listed_unused(answer: &Value) -> BTreeSet<String> {
    list(&answer["value"]["unused"])
        .iter()
        .map(|unused| {
            let name: Vec<&str> = list(&unused["name"]).iter().map(text).collect();
            format!(
                "{}#{}",
                text(&unused["declaration"]["span"]["file"]),
                name.join(".")
            )
        })
        .collect()
}

/// `file#Name` of each declaration that an answer lists, and the outcome.
fn unused(root: &std::path::Path, scope: &str) -> (String, BTreeSet<String>, Value) {
    let output = code(root, &["unused", scope, "--json"]);
    let answer: Value = serde_json::from_slice(&output.stdout).expect("one line of JSON");
    let listed = listed_unused(&answer);
    (text(&answer["kind"]).to_owned(), listed, answer)
}

#[test]
fn the_typescript_key_of_unused_declarations_holds_and_nothing_used_is_listed() {
    let root = make_fixture("typescript");
    let spec: Value = serde_json::from_str(include_str!("../fixtures/typescript/spec.json")).expect("the spec is JSON");
    let truly: BTreeSet<&str> = list(&spec["unused"]["trulyUnused"])
        .iter()
        .map(text)
        .collect();
    for folder in ["packages/core/src", "packages/app/src"] {
        let (kind, listed, answer) = unused(root.path(), folder);
        assert_eq!(kind, "answered", "{folder}: {answer}");
        let expected: BTreeSet<String> = truly
            .iter()
            .filter(|symbol| symbol.starts_with(folder))
            .map(|symbol| (*symbol).to_owned())
            .collect();
        assert_eq!(listed, expected, "{folder}");
        for used in list(&spec["unused"]["usedButEasyToMiss"]) {
            assert!(!listed.contains(text(&used["symbol"])), "{used}");
        }
    }
}

#[test]
fn the_rust_key_of_unused_declarations_holds_and_a_use_by_a_test_or_a_re_export_counts() {
    let root = make_fixture("rust");
    let (kind, listed, answer) = unused(root.path(), "src");
    assert_eq!(kind, "answered", "{answer}");
    // From the comments of the fixture: `helper` is used by `total`, `only_in_tests` by a test,
    // `area` only by a re-export, `Square` and `Square.new` by `total`. The test function and
    // the modules are not judged.
    assert_eq!(
        listed,
        BTreeSet::from(
            [
                "src/lib.rs#total",
                "src/lib.rs#never_used",
                "src/shapes.rs#Square.diagonal"
            ]
            .map(str::to_owned)
        )
    );
    // The scope contains lib.rs and shapes.rs.
    assert_eq!(answer["coverage"]["population"], 2);
}

#[test]
fn a_scope_that_is_not_in_the_workspace_is_refused() {
    let root = make_fixture("rust");
    let output = code(root.path(), &["unused", "src/missing", "--json"]);
    assert_eq!(output.status.code(), Some(3));
    let answer: Value = serde_json::from_slice(&output.stdout).expect("one line of JSON");
    assert_eq!(answer["kind"], "refused");
    assert_eq!(answer["refusal"]["kind"], "target_file_not_read");
    assert_eq!(answer["refusal"]["file"], "src/missing");
}

#[test]
fn a_workspace_without_sources_is_refused_instead_of_answered_empty() {
    let root = tempfile::tempdir().expect("an empty workspace");
    let answer = answer(root.path(), &["unused", "--json"], 3);
    assert_eq!(answer["kind"], "refused");
    assert_eq!(answer["refusal"]["kind"], "workspace_not_read");
}

#[test]
fn a_file_that_nobody_reads_leaves_an_answer_about_used_code_complete() {
    let root = crate::keys::workspace(
        &[
            ("src/used.ts", "export const used = 1;\n"),
            (
                "src/main.ts",
                "import { used } from './used';\nconsole.log(used);\n",
            ),
            ("src/alone.ts", "export const alone = 1;\n"),
            ("scripts/run.sh", "node src/alone.ts\n"),
        ],
        true,
    );
    let (kind, listed, answer) = unused(root.path(), "src/used.ts");
    assert_eq!((kind.as_str(), listed.len()), ("answered", 0), "{answer}");

    let (kind, _, answer) = unused(root.path(), "src/alone.ts");
    assert_eq!(
        kind, "incomplete",
        "the script may name this file: {answer}"
    );
}

#[test]
fn a_python_name_that_the_code_may_look_up_while_it_runs_is_not_called_unused() {
    let root = crate::keys::workspace(
        &[
            (
                "pyproject.toml",
                "[project]\nname = \"runtime\"\nversion = \"0\"\n",
            ),
            (
                "registry.py",
                "class Listed:\n    pass\n\n\nfor value in list(globals().values()):\n    print(value)\n",
            ),
            (
                "other.py",
                "def chosen():\n    pass\n\n\ndef lonely():\n    pass\n\n\nprint(\"chosen\")\n",
            ),
            ("state.py", "kept = 1\n"),
            (
                "maker.py",
                "import state\n\nexec(\"    value = state.kept.real\".strip(), {\"state\": state})\n",
            ),
        ],
        false,
    );
    let found = answer(root.path(), &["unused", ".", "--json"], 2);
    let names = |of: &str| -> Vec<String> {
        list(&found["value"][of])
            .iter()
            .map(|item| text(&item["name"][0]).to_owned())
            .collect()
    };
    assert_eq!(names("unused"), ["lonely"], "{found}");
    assert_eq!(names("undecided"), ["chosen", "Listed", "kept"], "{found}");
    answer(
        root.path(),
        &["can-delete", "registry.py#Listed", "--json"],
        2,
    );
}
