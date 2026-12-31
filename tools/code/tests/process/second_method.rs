//! `can-delete` and `unused` on the Astro fixture, through the built executable. An Astro page
//! calls `formatTitle`, and no provider reads Astro, so no answer may call `formatTitle` unused.
//! Fallow reads the script of the page and lists the functions it does not use, and it is the
//! second verdict on each TypeScript declaration. Its absence, its disagreement or a report of
//! another schema makes the answer incomplete, and never a yes.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::asking::{code, list, path_with_tsrs, text};
use crate::keys::make_fixture;
use crate::pinned::pinned_fallow;
use crate::unused::listed_unused;

/// The Astro fixture, copied. `node_modules` and `.astro` are made as an install and `astro sync`
/// make them; Git does not keep an empty folder, so the copy makes them itself.
fn astro(installed: bool) -> tempfile::TempDir {
    let root = make_fixture("astro");
    std::fs::create_dir_all(root.path().join(".astro")).expect("the types folder of Astro");
    if installed {
        std::fs::create_dir_all(root.path().join("node_modules")).expect("node_modules");
    }
    root
}

/// The kinds of the gaps that an answer holds, in its own order.
fn gap_kinds(answer: &Value) -> Vec<String> {
    list(&answer["coverage"]["gaps"])
        .iter()
        .map(|gap| text(&gap["kind"]).to_owned())
        .collect()
}

/// Whether an answer holds an unavailable evidence source with this program and install command.
fn unavailable_source(answer: &Value, program: &str, install: &str) -> bool {
    list(&answer["coverage"]["gaps"]).iter().any(|gap| {
        text(&gap["kind"]) == "evidence_source_unavailable"
            && text(&gap["program"]) == program
            && text(&gap["install"]) == install
    })
}

/// The answer of `can-delete` for one target.
fn can_delete(root: &Path, target: &str) -> Value {
    let output = code(root, &["can-delete", target, "--json"]);
    serde_json::from_slice(&output.stdout).expect("one line of JSON")
}

/// Every file and folder under `root` with its bytes, so that a question can be shown to write
/// nothing.
fn tree(root: &Path) -> BTreeMap<PathBuf, Option<Vec<u8>>> {
    let mut found = BTreeMap::new();
    let mut folders = vec![root.to_path_buf()];
    while let Some(folder) = folders.pop() {
        std::fs::read_dir(&folder)
            .expect("a folder of the workspace")
            .for_each(|entry| {
                let path = entry.expect("an entry of the workspace").path();
                let relative = path
                    .strip_prefix(root)
                    .expect("inside the workspace")
                    .to_path_buf();
                if path.is_dir() {
                    found.insert(relative, None);
                    folders.push(path);
                } else {
                    found.insert(relative, Some(std::fs::read(&path).expect("a file")));
                }
            });
    }
    found
}

#[test]
fn an_astro_page_that_calls_a_function_makes_its_deletion_incomplete_and_never_a_yes() {
    let root = astro(true);
    let answer = can_delete(root.path(), "src/lib/format.ts#formatTitle");
    assert_eq!(answer["kind"], "incomplete", "{answer}");
    let kinds = gap_kinds(&answer);
    // The page is in a language that no provider reads, and it holds the name: the gap names both.
    let names_the_page = list(&answer["coverage"]["gaps"]).iter().any(|gap| {
        text(&gap["kind"]) == "unread_language"
            && text(&gap["file"]) == "src/pages/index.astro"
            && text(&gap["language"]) == "astro"
    });
    assert!(names_the_page, "{answer}");
    // Fallow does not list the function as unused, and the native method finds no use of it.
    assert!(kinds.contains(&"sources_disagree".to_owned()), "{answer}");
}

#[test]
fn the_list_of_unused_declarations_leaves_out_the_function_that_the_page_calls() {
    let root = astro(true);
    let output = code(root.path(), &["unused", "src/lib", "--json"]);
    let answer: Value = serde_json::from_slice(&output.stdout).expect("one line of JSON");
    assert_eq!(answer["kind"], "incomplete", "{answer}");
    assert!(
        gap_kinds(&answer).contains(&"unread_language".to_owned()),
        "{answer}"
    );
    let names = listed_unused(&answer);
    assert!(!names.contains("src/lib/format.ts#formatTitle"), "{answer}");
    // The positive control: nothing refers to it, and Fallow lists it too, so it is still unused.
    assert!(names.contains("src/lib/format.ts#unusedHelper"), "{answer}");
}

#[test]
fn a_function_that_nothing_uses_is_a_yes_when_fallow_lists_it_too() {
    let root = astro(true);
    let answer = can_delete(root.path(), "src/lib/format.ts#unusedHelper");
    assert_eq!(answer["kind"], "answered", "{answer}");
}

#[test]
fn the_dead_code_probe_preserves_a_second_method_disagreement() {
    let root = astro(true);
    let found = crate::graph::answer(
        root.path(),
        &["probe", "dead-code", "--scope", "src/lib", "--json"],
        2,
    );
    assert_eq!(
        found["value"]["examined"],
        serde_json::json!(["src/lib/format.ts"])
    );
    let sites = list(&found["value"]["sites"]);
    assert_eq!(sites.len(), 1);
    assert_eq!(
        sites[0]["class"],
        serde_json::json!({"kind":"unused_declaration","name":["unusedHelper"]})
    );
    assert!(
        list(&found["coverage"]["gaps"])
            .iter()
            .any(|gap| { gap["kind"] == "source" && gap["gap"]["kind"] == "sources_disagree" })
    );
}

#[test]
fn without_node_modules_a_yes_is_incomplete_and_names_the_install_command() {
    let root = astro(false);
    let answer = can_delete(root.path(), "src/lib/format.ts#unusedHelper");
    assert_eq!(answer["kind"], "incomplete", "{answer}");
    assert!(
        unavailable_source(&answer, "node_modules", "npm install"),
        "{answer}"
    );
}

#[test]
fn without_the_pinned_fallow_a_yes_is_incomplete_and_names_the_program() {
    let root = astro(true);
    let store = tempfile::tempdir().expect("an empty program store");
    let output = crate::asking::command()
        .args([
            "can-delete",
            "src/lib/format.ts#unusedHelper",
            "--json",
            "--workspace",
        ])
        .arg(root.path())
        .env("PATH", path_with_tsrs())
        .env("XDG_DATA_HOME", store.path())
        .output()
        .expect("run code");
    let answer: Value = serde_json::from_slice(&output.stdout).expect("one line of JSON");
    assert_eq!(answer["kind"], "incomplete", "{answer}");
    assert!(
        unavailable_source(
            &answer,
            &pinned_fallow(),
            "`./code-belt-setup fallow` in the folder of the binary release, or in the Code Belt source `cargo run --locked -p ait-release --example code-belt-setup -- fallow`"
        ),
        "{answer}"
    );
}

#[test]
fn a_question_writes_nothing_into_the_workspace() {
    let root = astro(true);
    let before = tree(root.path());
    let _ = can_delete(root.path(), "src/lib/format.ts#unusedHelper");
    let _ = code(root.path(), &["unused", "src", "--json"]);
    assert_eq!(tree(root.path()), before);
    assert!(!root.path().join(".fallow").exists());
}
