//! The export map of a package, and the default entry of a package without one, which Fallow reads as
//! use. An export of a private package keeps the native verdict and names the limit. An export of a
//! package that may be published makes the answer incomplete, with a named gap, and never a yes. Both
//! run through the built executable.

use std::path::Path;

use serde_json::{Value, json};

use crate::asking::{code, list, text};
use crate::keys::make_fixture;
use crate::unused::listed_unused;

/// The answer of `can-delete` for one target.
fn can_delete(root: &Path, target: &str) -> Value {
    let output = code(root, &["can-delete", target, "--json"]);
    serde_json::from_slice(&output.stdout).expect("one line of JSON")
}

/// The answer of `unused` for one scope.
fn unused(root: &Path, scope: &str) -> Value {
    let output = code(root, &["unused", scope, "--json"]);
    serde_json::from_slice(&output.stdout).expect("one line of JSON")
}

/// The public-package fixture, made real, with its packages installed.
fn public_package() -> tempfile::TempDir {
    let root = make_fixture("public-package");
    std::fs::create_dir_all(root.path().join("node_modules")).expect("installed packages");
    root
}

/// The gaps of an answer whose kind is `public_package_export`.
fn public_package_gaps(answer: &Value) -> Vec<Value> {
    list(&answer["coverage"]["gaps"])
        .iter()
        .filter(|gap| text(&gap["kind"]) == "public_package_export")
        .cloned()
        .collect()
}

#[test]
fn an_export_map_of_a_private_package_keeps_the_native_verdict_and_names_the_limit() {
    let root = make_fixture("typescript");
    let answer = can_delete(root.path(), "packages/core/src/unused.ts#deadExport");
    // An answer that is complete has no gap list: `answered` says that every place has a verdict.
    assert_eq!(answer["kind"], "answered", "{answer}");
    let limits = list(&answer["value"]["limits"]);
    assert!(
        limits.contains(&json!({
            "retained_by_package_exports": { "package": "@fix/core", "export": "./*" }
        })),
        "{answer}"
    );
}

#[test]
fn the_unused_list_of_a_private_package_names_the_same_limit_and_lists_the_export() {
    let root = make_fixture("typescript");
    let answer = unused(root.path(), "packages/core/src");
    assert_eq!(answer["kind"], "answered", "{answer}");
    assert!(
        listed_unused(&answer).contains("packages/core/src/unused.ts#deadExport"),
        "{answer}"
    );
    assert!(
        list(&answer["value"]["limits"]).contains(&json!({
            "retained_by_package_exports": { "package": "@fix/core", "export": "./*" }
        })),
        "{answer}"
    );
}

#[test]
fn an_export_map_of_a_package_that_may_be_published_makes_the_deletion_incomplete_never_a_yes() {
    let root = public_package();
    let answer = can_delete(root.path(), "packages/pub/src/unused.ts#publishedUnused");
    assert_eq!(answer["kind"], "incomplete", "{answer}");
    assert_eq!(
        public_package_gaps(&answer),
        vec![json!({
            "kind": "public_package_export",
            "file": "packages/pub/src/unused.ts",
            "at": [{ "line": 1, "column": 17 }],
            "package": "@fix/pub",
            "export": "./*",
        })],
        "{answer}"
    );
}

#[test]
fn the_unused_list_of_a_package_that_may_be_published_drops_the_export_and_names_it_by_its_gap() {
    let root = public_package();
    let answer = unused(root.path(), "packages/pub/src");
    assert_eq!(answer["kind"], "incomplete", "{answer}");
    assert!(
        !listed_unused(&answer).contains("packages/pub/src/unused.ts#publishedUnused"),
        "{answer}"
    );
    let gaps = public_package_gaps(&answer);
    assert_eq!(
        gaps.iter()
            .filter(|gap| !list(&gap["at"]).is_empty())
            .count(),
        2,
        "{answer}"
    );
    assert_eq!(
        gaps.iter()
            .filter(|gap| list(&gap["at"]).is_empty())
            .count(),
        2,
        "{answer}"
    );
}

#[test]
fn a_default_entry_of_a_private_package_keeps_the_native_verdict_and_names_the_entry_file() {
    let root = make_fixture("typescript");
    let answer = can_delete(root.path(), "packages/app/src/main.ts#main");
    assert_eq!(answer["kind"], "answered", "{answer}");
    assert!(
        list(&answer["value"]["limits"]).contains(&json!({
            "retained_by_entry": { "file": "packages/app/src/main.ts", "source": "default index" }
        })),
        "{answer}"
    );
}

#[test]
fn a_default_entry_of_a_package_that_may_be_published_makes_the_deletion_incomplete_through_its_root() {
    let root = public_package();
    let answer = can_delete(root.path(), "packages/tool/src/main.ts#toolUnused");
    assert_eq!(answer["kind"], "incomplete", "{answer}");
    assert_eq!(
        public_package_gaps(&answer),
        vec![json!({
            "kind": "public_package_export",
            "file": "packages/tool/src/main.ts",
            "at": [{ "line": 1, "column": 17 }],
            "package": "@fix/tool",
            "export": ".",
        })],
        "{answer}"
    );
}

#[test]
fn the_unused_list_of_a_default_entry_that_may_be_published_drops_the_export_and_names_it_by_its_gap() {
    let root = public_package();
    let answer = unused(root.path(), "packages/tool/src");
    assert_eq!(answer["kind"], "incomplete", "{answer}");
    assert!(
        !listed_unused(&answer).contains("packages/tool/src/main.ts#toolUnused"),
        "{answer}"
    );
    let gaps = public_package_gaps(&answer);
    assert_eq!(
        gaps.iter()
            .filter(|gap| !list(&gap["at"]).is_empty())
            .count(),
        1,
        "{answer}"
    );
    assert_eq!(
        gaps.iter()
            .filter(|gap| list(&gap["at"]).is_empty())
            .count(),
        1,
        "{answer}"
    );
}
