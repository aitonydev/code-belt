use serde_json::{Value, json};

use crate::asking::{list, text};
use crate::keys::{make_fixture, workspace};

use super::support::{call, receipts, stand_in_isort};

fn read_answer(output: &std::process::Output) -> (Option<i32>, Value) {
    let value = serde_json::from_slice(&output.stdout).expect("one JSON answer");
    (output.status.code(), value)
}

fn listed_action(root: &std::path::Path, state: &std::path::Path) -> (Option<i32>, Value) {
    read_answer(&call(
        root,
        state,
        &["change", "list", "src/lib.rs:8:5-8:16", "--json"],
        None,
        &[],
    ))
}

/// `change imports <file> --apply` in `root`.
fn organized(root: &std::path::Path, file: &str) -> (Option<i32>, Value) {
    let state = tempfile::tempdir().expect("a state folder");
    let words = ["change", "imports", file, "--apply", "--json"];
    read_answer(&call(root, state.path(), &words, None, &[]))
}

#[test]
fn rust_analyzer_lists_stable_actions_for_a_source_range() {
    let root = make_fixture("rust");
    let state = tempfile::tempdir().expect("a state folder");
    let (status, answer) = listed_action(root.path(), state.path());
    assert_eq!(status, Some(0), "{answer}");
    assert_eq!(answer["kind"], "answered", "{answer}");
    assert_eq!(answer["value"]["provider"]["name"], "rust-analyzer");
    let actions = list(&answer["value"]["actions"]);
    assert!(
        !actions.is_empty(),
        "the selected expression has provider actions"
    );
    assert!(
        actions
            .iter()
            .all(|action| { text(&action["name"]).starts_with("lsp-") && !text(&action["title"]).is_empty() })
    );
}

#[test]
fn a_provider_action_applies_verifies_and_recovers_through_one_receipt() {
    let root = make_fixture("rust");
    let state = tempfile::tempdir().expect("a state folder");
    let original = std::fs::read(root.path().join("src/lib.rs")).expect("the source");
    let (status, answer) = listed_action(root.path(), state.path());
    assert_eq!(status, Some(0), "{answer}");
    let actions = list(&answer["value"]["actions"]);
    let extract = actions
        .iter()
        .find(|action| text(&action["kind"]).starts_with("refactor.extract"))
        .expect("rust-analyzer offers an extract action");
    let action_name = text(&extract["name"]);
    let (status, applied) = read_answer(&call(
        root.path(),
        state.path(),
        &[
            "change",
            "action",
            "src/lib.rs:8:5-8:16",
            "--action",
            action_name,
            "--apply",
            "--json",
        ],
        None,
        &[],
    ));
    assert_eq!(status, Some(0), "{applied}");
    assert_eq!(applied["value"]["effected"], "applied");
    assert_eq!(applied["value"]["done"]["verification"]["kind"], "passed");
    let receipt = text(&applied["value"]["done"]["recovery"]["receipt"]);
    assert_ne!(
        std::fs::read(root.path().join("src/lib.rs")).expect("the edited source"),
        original
    );
    assert!(
        receipts(state.path())
            .join(receipt)
            .join("manifest.json")
            .is_file()
    );

    let (status, recovered) = read_answer(&call(
        root.path(),
        state.path(),
        &["change", "recover", receipt, "--json"],
        None,
        &[],
    ));
    assert_eq!(status, Some(0), "{recovered}");
    assert_eq!(recovered["value"]["restored"], json!(["src/lib.rs"]));
    assert_eq!(
        std::fs::read(root.path().join("src/lib.rs")).expect("the recovered source"),
        original
    );
}

#[test]
fn typescript_imports_are_organized_through_the_servers_own_sub_kind() {
    let root = workspace(
        &[
            (
                "src/api.ts",
                "export const Alpha = 1;\nexport const Zebra = 2;\n",
            ),
            (
                "src/main.ts",
                "import { Zebra, Alpha } from './api';\nexport const result = Alpha + Zebra;\n",
            ),
        ],
        true,
    );
    let (status, applied) = organized(root.path(), "src/main.ts");
    assert_eq!(status, Some(0), "{applied}");
    assert_eq!(applied["value"]["effected"], "applied", "{applied}");
    assert_eq!(
        std::fs::read_to_string(root.path().join("src/main.ts")).expect("the organized source"),
        "import { Alpha, Zebra } from './api';\nexport const result = Alpha + Zebra;\n",
    );
    // The server writes the same lines again, which is no change.
    let (status, again) = organized(root.path(), "src/main.ts");
    assert_eq!(status, Some(0), "{again}");
    assert_eq!(again["value"]["effected"], "planned", "{again}");
    assert_eq!(again["value"]["plan"]["edits"], json!([]), "{again}");
}

/// Organizes the imports of `tool/main.py`, which must end with `expected`.
fn organizes_to(root: &std::path::Path, expected: &str) {
    let (status, applied) = organized(root, "tool/main.py");
    assert_eq!(status, Some(0), "{applied}");
    let written = std::fs::read_to_string(root.join("tool/main.py")).expect("the organized source");
    assert_eq!(written, expected);
}

#[test]
fn python_imports_are_organized_by_ruff_with_the_settings_of_the_project() {
    let source = "from tool.api import zebra\nimport sys\nimport os\n\nprint(os.name, sys.path, zebra)\n";
    let root = workspace(
        &[
            (
                "pyproject.toml",
                "[tool.ruff.lint.isort]\nforce-sort-within-sections = true\nknown-first-party = [\"tool\"]\n",
            ),
            ("tool/__init__.py", ""),
            ("tool/api.py", "zebra = 1\n"),
            ("tool/main.py", source),
        ],
        true,
    );
    organizes_to(
        root.path(),
        "import os\nimport sys\n\nfrom tool.api import zebra\n\nprint(os.name, sys.path, zebra)\n",
    );
}

#[test]
fn the_imports_of_a_project_that_sorts_with_isort_are_organized_by_its_own_isort() {
    let source = "import sys\nimport os\n\nprint(os.name, sys.path)\n";
    let files = [
        ("pyproject.toml", "[tool.isort]\nprofile = \"black\"\n"),
        ("tool/main.py", source),
    ];
    let root = workspace(&files, true);
    stand_in_isort(root.path());
    organizes_to(
        root.path(),
        "import os\nimport sys\n\nprint(os.name, sys.path)\n",
    );
}

#[test]
fn a_python_project_that_sorts_with_isort_and_has_none_installed_is_refused_with_the_way_to_get_it() {
    let source = "import sys\nimport os\n\nprint(os.name, sys.path)\n";
    let root = workspace(
        &[
            ("pyproject.toml", "[tool.isort]\nprofile = \"black\"\n"),
            ("tool/main.py", source),
        ],
        true,
    );
    let (status, refused) = organized(root.path(), "tool/main.py");
    assert_eq!(status, Some(3), "{refused}");
    assert!(refused.to_string().contains("install it"), "{refused}");
    assert_eq!(
        std::fs::read_to_string(root.path().join("tool/main.py")).expect("the source"),
        source
    );
}

#[test]
fn an_action_name_the_span_does_not_offer_is_refused() {
    let root = workspace(&[("src/main.ts", "export const value = 1;\n")], true);
    let state = tempfile::tempdir().expect("a state folder");
    let (status, listed) = read_answer(&call(
        root.path(),
        state.path(),
        &["change", "list", "src/main.ts:1:1", "--json"],
        None,
        &[],
    ));
    assert_eq!(status, Some(0), "{listed}");
    assert_eq!(listed["kind"], "answered", "{listed}");
    // tsrs lists its source actions only when their kinds are asked for, as the list does.
    assert!(
        list(&listed["value"]["actions"])
            .iter()
            .any(|action| action["title"] == "Organize Imports" && action["kind"] == "source.organizeImports.ts"),
        "{listed}"
    );
    let printed = call(
        root.path(),
        state.path(),
        &["change", "list", "src/main.ts:1:1"],
        None,
        &[],
    );
    assert_eq!(printed.status.code(), Some(0));
    let printed = String::from_utf8(printed.stdout).expect("text output");
    assert!(printed.starts_with("actions offered:\n"), "{printed}");

    let (status, refused) = read_answer(&call(
        root.path(),
        state.path(),
        &[
            "change",
            "action",
            "src/main.ts:1:1",
            "--action",
            "lsp-not-offered",
            "--json",
        ],
        None,
        &[],
    ));
    assert_eq!(status, Some(3), "{refused}");
    assert_eq!(
        refused["refusal"]["why"]["kind"], "action_not_offered",
        "{refused}"
    );
}

/// `Write` is unused in the library and used by its unit tests, so it stays.
#[test]
fn rust_imports_that_every_build_calls_unused_are_removed() {
    let root = workspace(
        &[
            (
                "Cargo.toml",
                "[package]\nname = \"tidy\"\nversion = \"0.0.0\"\nedition = \"2024\"\n",
            ),
            (
                "src/lib.rs",
                "use std::collections::{BTreeMap, HashSet};\nuse std::fmt::Write;\nuse std::io::Read;\n\n\
                 pub fn none() -> BTreeMap<u8, u8> {\n    BTreeMap::new()\n}\n\n#[cfg(test)]\nmod tests {\n    use super::*;\n\
                 \n    #[test]\n    fn writes() {\n        let mut text = String::new();\n        write!(text, \"a\").unwrap();\n\
                     }\n}\n",
            ),
        ],
        true,
    );
    let state = tempfile::tempdir().expect("a state folder");
    let imports = || {
        read_answer(&call(
            root.path(),
            state.path(),
            &["change", "imports", "src/lib.rs", "--apply", "--json"],
            None,
            &[],
        ))
    };
    let (status, applied) = imports();
    assert_eq!(status, Some(0), "{applied}");
    assert_eq!(
        applied["value"]["done"]["verification"]["kind"], "passed",
        "{applied}"
    );
    let after = std::fs::read_to_string(root.path().join("src/lib.rs")).expect("the cleaned source");
    assert!(
        after.starts_with("use std::collections::BTreeMap;\nuse std::fmt::Write;\n\npub fn none"),
        "{after}"
    );
    let (status, clean) = imports();
    assert_eq!(status, Some(3), "{clean}");
    assert!(
        clean["refusal"]["why"]["reason"]
            .as_str()
            .is_some_and(|reason| reason.contains("no import")),
        "{clean}"
    );
}

#[test]
fn imports_keep_a_name_used_by_another_cargo_target() {
    let root = workspace(
        &[
            (
                "Cargo.toml",
                "[package]\nname = \"tidy\"\nversion = \"0.0.0\"\nedition = \"2024\"\n",
            ),
            ("src/lib.rs", "pub struct Command;\npub struct Frame;\n"),
            (
                "examples/shared/imports.rs",
                "use tidy::Command;\nuse tidy::Frame;\n",
            ),
            (
                "examples/reads_frame.rs",
                "include!(\"shared/imports.rs\");\nfn main() { let _frame: Frame = Frame; }\n",
            ),
            (
                "examples/ignores_frame.rs",
                "include!(\"shared/imports.rs\");\nfn main() {}\n",
            ),
        ],
        true,
    );
    let (status, answer) = organized(root.path(), "examples/shared/imports.rs");
    assert_eq!(status, Some(0), "{answer}");
    assert_eq!(answer["value"]["done"]["verification"]["kind"], "passed");
    assert_eq!(
        std::fs::read_to_string(root.path().join("examples/shared/imports.rs")).expect("the cleaned shared source"),
        "use tidy::Frame;\n"
    );
}

#[test]
fn a_script_selection_names_the_missing_refactoring_provider() {
    let root = workspace(&[("src/main.ts", "export const value = 2 + 3;\n")], true);
    let state = tempfile::tempdir().expect("a state folder");
    let output = crate::asking::command()
        .args([
            "change",
            "list",
            "src/main.ts:1:22-1:26",
            "--json",
            "--workspace",
        ])
        .arg(root.path())
        .env("PATH", crate::asking::path_with_tsrs())
        .env("XDG_STATE_HOME", state.path())
        .env("XDG_CACHE_HOME", state.path().join("cache"))
        .env_remove("CODE_BELT_COMPONENTS_DIR")
        .output()
        .expect("run code without the optional server");
    let (status, answer) = read_answer(&output);
    assert_eq!(status, Some(2), "{answer}");
    assert!(
        answer["coverage"]["gaps"]
            .to_string()
            .contains("CODE_BELT_COMPONENTS_DIR"),
        "{answer}"
    );
    assert!(
        list(&answer["value"]["actions"])
            .iter()
            .any(|action| action["title"] == "Organize Imports")
    );
}
