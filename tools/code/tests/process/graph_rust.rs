//! Rust module edges: the module tree of each crate, renamed workspace dependencies, unknown
//! modules and the evidence that is missing when Cargo cannot run.

use std::path::Path;

use serde_json::{Value, json};

use crate::asking::{list, text};
use crate::graph::answer;
use crate::keys::workspace;

#[test]
fn graph_resolves_rust_modules_and_renamed_workspace_dependencies() {
    let root = workspace(
        &[
            (
                "Cargo.toml",
                r#"[workspace]
members = ["reader", "writer"]
resolver = "3"
"#,
            ),
            (
                "writer/Cargo.toml",
                r#"[package]
name = "writer"
version = "0.0.0"
edition = "2024"
"#,
            ),
            (
                "reader/Cargo.toml",
                r#"[package]
name = "reader"
version = "0.0.0"
edition = "2024"
[dependencies.writer_alias]
package = "writer"
path = "../writer"
"#,
            ),
            ("writer/src/lib.rs", "pub mod storage;\n"),
            ("writer/src/storage.rs", "pub fn write() {}\n"),
            (
                "reader/src/lib.rs",
                "mod local;\npub use writer_alias::storage::{write};\n",
            ),
            (
                "reader/src/local.rs",
                "use super::write;\npub fn run() { write(); }\n",
            ),
        ],
        false,
    );
    let target = "writer/src/storage.rs";
    let incoming = answer(root.path(), &["refs", target, "--json"], 0);
    let edges = list(&incoming["value"]["moduleEdges"]);
    let sources: Vec<_> = edges
        .iter()
        .map(|edge| text(&edge["from"]["file"]))
        .collect();
    assert_eq!(sources, ["reader/src/lib.rs", "writer/src/lib.rs"]);
    assert_eq!(edges[0]["kind"], "re_export");
    assert_eq!(edges[0]["origin"]["program"]["name"], "cargo");
    let outgoing = answer(root.path(), &["uses", "reader/src/local.rs", "--json"], 0);
    let uses = list(&outgoing["value"]["moduleEdges"]);
    assert_eq!(uses.len(), 1);
    assert_eq!(uses[0]["to"], "reader/src/lib.rs");
    assert!(!root.path().join("Cargo.lock").exists());
    assert!(!root.path().join("target").exists());
}

#[test]
fn graph_names_a_target_accepted_in_its_legacy_edition() {
    let root = workspace(
        &[
            (
                "Cargo.toml",
                "[package]\nname = \"legacy-syntax\"\nversion = \"0.0.0\"\nedition = \"2015\"\n",
            ),
            (
                "src/lib.rs",
                "pub fn f() -> Result<u8, ()> { try!(Ok(1)) }\n",
            ),
        ],
        false,
    );
    let result = incomplete_uses_of_source_file(root.path(), None);
    assert!(
        list(&result["coverage"]["gaps"]).iter().any(|gap| {
            gap["file"] == "src/lib.rs"
                && gap["reason"]
                    .as_str()
                    .is_some_and(|reason| reason.contains("ra_ap_syntax") && reason.contains("Cargo edition 2015"))
        }),
        "{result}"
    );
}

#[test]
fn graph_reports_a_rust_import_whose_module_is_unknown() {
    let root = workspace(
        &[
            (
                "Cargo.toml",
                "[package]\nname = \"unknown-import\"\nversion = \"0.0.0\"\nedition = \"2024\"\n",
            ),
            ("src/lib.rs", "use crate::absent::item;\n"),
        ],
        false,
    );
    let result = answer(root.path(), &["uses", "src/lib.rs", "--json"], 2);
    assert_eq!(result["value"]["moduleEdges"], json!([]));
    let gaps = list(&result["coverage"]["gaps"]);
    assert_eq!(gaps.len(), 1);
    assert_eq!(gaps[0]["kind"], "unresolved_import");
    assert_eq!(gaps[0]["specifier"], "crate::absent::item");
}

/// Runs `code-belt uses src/lib.rs` in `root`, which must answer incomplete: exit 2, with no module edge.
/// A `search_path` replaces the search path of the command.
fn incomplete_uses_of_source_file(root: &Path, search_path: Option<&Path>) -> Value {
    let mut command = crate::asking::command();
    command
        .args(["uses", "src/lib.rs", "--json", "--workspace"])
        .arg(root);
    if let Some(path) = search_path {
        command.env("PATH", path);
    }
    let output = command.output().expect("run Code Belt");
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    let value: Value = serde_json::from_slice(&output.stdout).expect("one outcome");
    assert_eq!(value["value"]["moduleEdges"], json!([]));
    value
}

#[test]
fn graph_names_cargo_when_rust_module_evidence_is_unavailable() {
    let root = workspace(&[("src/lib.rs", "pub fn present() {}\n")], false);
    let empty = tempfile::tempdir().expect("empty search path");
    let value = incomplete_uses_of_source_file(root.path(), Some(empty.path()));
    let gaps = list(&value["coverage"]["gaps"]);
    assert_eq!(gaps.len(), 1);
    assert_eq!(gaps[0]["kind"], "evidence_source_unavailable");
    assert_eq!(gaps[0]["program"], "cargo");
    assert_eq!(gaps[0]["source"], "module_graph");
}

/// A manifest that Cargo cannot read is a gap of the file it owns. Cargo runs here, so the gap is
/// the manifest's own, not the missing program that the test above names.
#[test]
fn graph_names_the_manifest_that_cargo_cannot_read() {
    let root = workspace(
        &[
            ("Cargo.toml", "[package\nname = \"broken\"\n"),
            ("src/lib.rs", "pub fn present() {}\n"),
        ],
        false,
    );
    let value = incomplete_uses_of_source_file(root.path(), None);
    // The manifest is a gap, and the source file it would own has no owner, so it is a gap too.
    let gaps = list(&value["coverage"]["gaps"]);
    assert_eq!(gaps.len(), 2, "{value}");
    assert_eq!(gaps[0]["kind"], "no_verdict", "{value}");
    assert_eq!(gaps[0]["file"], "Cargo.toml", "{value}");
    assert_eq!(gaps[0]["at"], json!([]), "{value}");
    assert_eq!(gaps[1]["kind"], "unowned_file", "{value}");
    assert_eq!(gaps[1]["file"], "src/lib.rs", "{value}");
}

#[test]
fn graph_loads_a_path_attribute_beside_a_non_mod_rs_source() {
    let root = workspace(
        &[
            (
                "Cargo.toml",
                "[package]\nname=\"path-owner\"\nversion=\"0.0.0\"\nedition=\"2024\"\n",
            ),
            ("src/lib.rs", "mod executable;\n"),
            (
                "src/executable.rs",
                "#[cfg(test)]\n#[path = \"executable_tests.rs\"]\nmod tests;\n",
            ),
            ("src/executable_tests.rs", "#[test]\nfn parser_test() {}\n"),
        ],
        false,
    );
    let value = answer(root.path(), &["uses", "src/executable.rs", "--json"], 0);
    let edges = list(&value["value"]["moduleEdges"]);
    assert_eq!(edges.len(), 1, "{value}");
    assert_eq!(edges[0]["to"], "src/executable_tests.rs", "{value}");
    assert!(!root.path().join("Cargo.lock").exists());
}

#[test]
fn graph_normalizes_parent_relative_module_paths_within_the_workspace() {
    let root = workspace(
        &[
            (
                "Cargo.toml",
                "[package]\nname=\"parent-path-owner\"\nversion=\"0.0.0\"\nedition=\"2024\"\n",
            ),
            ("src/lib.rs", "mod owner;\n"),
            (
                "src/owner.rs",
                "#[cfg(test)]\n#[path = \"../checks/suite.rs\"]\nmod tests;\n",
            ),
            ("checks/suite.rs", "#[test]\nfn owned_test() {}\n"),
        ],
        false,
    );
    let value = answer(root.path(), &["uses", "src/owner.rs", "--json"], 0);
    let edges = list(&value["value"]["moduleEdges"]);
    assert_eq!(edges.len(), 1, "{value}");
    assert_eq!(edges[0]["to"], "checks/suite.rs", "{value}");
}

#[test]
fn graph_resolves_grouped_renamed_exports_from_an_invoked_fixed_macro() {
    let root = workspace(
        &[
            (
                "Cargo.toml",
                "[package]\nname=\"macro-exports\"\nversion=\"0.0.0\"\nedition=\"2024\"\n",
            ),
            (
                "src/lib.rs",
                "mod wire;\npub use wire::safe::{deserialize as deserialize_safe, serialize as serialize_safe};\n",
            ),
            (
                "src/wire.rs",
                "macro_rules! codec { () => { pub fn deserialize() {} pub fn serialize() {} }; }\npub mod safe { codec!(); }\n",
            ),
        ],
        false,
    );
    let value = answer(root.path(), &["uses", "src/lib.rs", "--json"], 0);
    let exports: Vec<_> = list(&value["value"]["moduleEdges"])
        .iter()
        .filter(|edge| edge["kind"] == "re_export")
        .collect();
    assert_eq!(exports.len(), 2, "{value}");
    assert!(
        exports.iter().all(|edge| edge["to"] == "src/wire.rs"),
        "{value}"
    );
}

#[test]
fn an_uninvoked_macro_does_not_declare_exported_names() {
    let root = workspace(
        &[
            (
                "Cargo.toml",
                "[package]\nname=\"uninvoked-macro\"\nversion=\"0.0.0\"\nedition=\"2024\"\n",
            ),
            (
                "src/lib.rs",
                "mod wire;\npub use wire::safe::deserialize as deserialize_safe;\n",
            ),
            (
                "src/wire.rs",
                "macro_rules! codec { () => { pub fn deserialize() {} }; }\npub mod safe {}\n",
            ),
        ],
        false,
    );
    let value = answer(root.path(), &["uses", "src/lib.rs", "--json"], 2);
    assert_unresolved_import(&value, "wire::safe::deserialize");
}

#[test]
fn an_opaque_macro_shadow_does_not_reuse_a_parent_macros_names() {
    let root = workspace(
        &[
            (
                "Cargo.toml",
                "[package]\nname=\"shadowed-macro\"\nversion=\"0.0.0\"\nedition=\"2024\"\n",
            ),
            (
                "src/lib.rs",
                "mod wire;\npub use wire::safe::deserialize;\n",
            ),
            (
                "src/wire.rs",
                "macro_rules! codec { () => { pub fn deserialize() {} }; }\npub mod safe { macro_rules! codec { ($($unused:tt)*) => { pub fn other() {} }; } codec!(); }\n",
            ),
        ],
        false,
    );
    let value = answer(root.path(), &["uses", "src/lib.rs", "--json"], 2);
    assert_unresolved_import(&value, "wire::safe::deserialize");
}

fn assert_unresolved_import(value: &Value, specifier: &str) {
    assert!(
        list(&value["coverage"]["gaps"])
            .iter()
            .any(|gap| gap["kind"] == "unresolved_import" && gap["specifier"] == specifier),
        "{value}"
    );
}
