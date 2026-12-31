//! The convention source of a framework workspace, through the built executable. A framework is
//! detected from its manifest. A framework's route is used by its convention, so no declaration in
//! it is unused and it cannot be deleted. A source that cannot say what the framework reaches makes
//! the answer incomplete and names what is missing; it never becomes an empty list.

use std::path::Path;
use std::process::{Command, Output};

use serde_json::{Value, json};

#[path = "conventions/route_evidence.rs"]
mod route_evidence;

use crate::asking::path_with_tsrs;
use crate::keys::workspace;
use crate::pinned::{pinned_fallow, pinned_fallow_version};

const EXPO_MANIFEST: (&str, &str) = (
    "package.json",
    r#"{ "name": "app", "version": "0.0.0", "dependencies": { "expo-router": "4.0.0" } }"#,
);
const PLAIN_MANIFEST: (&str, &str) = (
    "package.json",
    r#"{ "name": "app", "version": "0.0.0", "dependencies": { "react": "18.3.1" } }"#,
);
const APP_JSON: (&str, &str) = (
    "app.json",
    r#"{ "expo": { "name": "app", "slug": "app" } }"#,
);
const ROUTE: (&str, &str) = (
    "app/index.tsx",
    "export default function Home() {\n  return null;\n}\n",
);
const SOURCE: (&str, &str) = (
    "src/util.ts",
    "export function helper(): number {\n  return 1;\n}\n",
);
const INSTALLED_EXPO: (&str, &str) = (
    "node_modules/expo-router/package.json",
    r#"{ "name": "expo-router", "version": "4.0.0" }"#,
);

/// Runs `code-belt` in the workspace with the given arguments. `store` moves the program store, so the
/// pinned Fallow is not found there; the language server is still on the path.
fn code(root: &Path, store: Option<&Path>, args: &[&str]) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_code-belt"));
    command
        .env("CODE_BELT_SESSIONS", "call")
        .args(args)
        .arg("--workspace")
        .arg(root)
        .env("PATH", path_with_tsrs());
    if let Some(store) = store {
        command.env("XDG_DATA_HOME", store);
    }
    command.output().expect("Code Belt starts")
}

/// Runs `unused` on the source of the workspace.
fn unused(root: &Path, store: Option<&Path>) -> Output {
    code(root, store, &["unused", "src", "--json"])
}

/// The gap of a convention source that cannot give evidence, as the contract writes it.
fn unavailable(program: &str, install: &str) -> Value {
    json!({
        "kind": "evidence_source_unavailable",
        "source": "convention_source",
        "program": program,
        "install": install
    })
}

/// The framework use of the Expo route, with the origin that the pinned Fallow gives it.
fn expo_route_use() -> Value {
    json!({
        "framework": "expo-router",
        "file": "app/index.tsx",
        "origin": {
            "source": "convention_source",
            "program": {"name": "fallow", "version": pinned_fallow_version()}
        }
    })
}

fn answer(output: &Output) -> Value {
    serde_json::from_slice(&output.stdout).expect("the answer is JSON")
}

/// Asserts that the answer is incomplete, with exactly the one gap given.
fn assert_incomplete_with(output: &Output, gap: &Value) {
    let found = answer(output);
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(found["kind"], "incomplete");
    assert_eq!(found["coverage"]["gaps"], json!([gap]));
}

fn first_line(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .next()
        .unwrap_or_default()
        .to_owned()
}

#[test]
fn a_framework_without_installed_packages_is_incomplete_and_names_the_install() {
    let root = workspace(&[EXPO_MANIFEST, APP_JSON, ROUTE, SOURCE], false);
    // The helper installs the packages; this case has none.
    std::fs::remove_dir(root.path().join("node_modules")).expect("no installed packages");
    let output = unused(root.path(), None);
    assert_incomplete_with(&output, &unavailable("node_modules", "npm install"));
}

#[test]
fn a_framework_whose_pinned_fallow_is_not_installed_is_incomplete_and_names_the_program() {
    let root = workspace(
        &[EXPO_MANIFEST, APP_JSON, ROUTE, SOURCE, INSTALLED_EXPO],
        false,
    );
    let store = tempfile::tempdir().expect("an empty store");
    let output = unused(root.path(), Some(store.path()));
    assert_incomplete_with(
        &output,
        &unavailable(
            &pinned_fallow(),
            "`./code-belt-setup fallow` in the folder of the binary release, or in the Code Belt source `cargo run --locked -p ait-release --example code-belt-setup -- fallow`",
        ),
    );
}

/// Another package might be a framework that only Fallow knows. That can add a use to a declaration
/// that has none, and it takes none away from one that has.
#[test]
fn without_a_known_framework_a_missing_fallow_leaves_open_only_that_nothing_uses_a_symbol() {
    let source = "export const used = 1;\nexport const idle = 2;\nconsole.log(used);\n";
    let root = workspace(&[PLAIN_MANIFEST, ("src/index.ts", source)], false);
    let store = tempfile::tempdir().expect("an empty store");
    let refs = |name: &str| {
        code(
            root.path(),
            Some(store.path()),
            &["refs", &format!("src/index.ts#{name}"), "--json"],
        )
    };
    let used = refs("used");
    assert_eq!(used.status.code(), Some(0), "{}", answer(&used));
    let limits = answer(&used)["value"]["limits"].to_string();
    assert!(
        limits.contains("framework_conventions_not_read"),
        "{limits}"
    );
    let idle = answer(&refs("idle"));
    assert_eq!(idle["kind"], "incomplete", "{idle}");
    assert_eq!(
        idle["coverage"]["gaps"][0]["source"], "convention_source",
        "{idle}"
    );
}

#[test]
fn a_workspace_without_a_framework_has_no_convention_gap() {
    let root = workspace(&[PLAIN_MANIFEST, SOURCE], false);
    let output = unused(root.path(), None);
    let found = answer(&output);
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(found["kind"], "answered");
    assert_eq!(
        found["coverage"]["gaps"],
        Value::Null,
        "an answered outcome omits the list of gaps when it has none"
    );
}

#[test]
fn a_missing_app_json_leaves_the_route_undecided_and_names_the_file() {
    let root = workspace(&[EXPO_MANIFEST, ROUTE, INSTALLED_EXPO], false);
    let output = code(root.path(), None, &["unused", "app", "--json"]);
    assert_incomplete_with(
        &output,
        &unavailable(
            &format!(
                "{} (plugin expo-router reads app.json, which is missing)",
                pinned_fallow()
            ),
            "create app.json",
        ),
    );
    assert_eq!(
        answer(&output)["value"]["unused"],
        json!([]),
        "the route is undecided, so it is listed as neither unused nor used"
    );
}

#[test]
fn an_app_config_in_typescript_serves_the_route_plugin_as_app_json_does() {
    let config = (
        "app.config.ts",
        "export default { expo: { name: \"app\", slug: \"app\" } };\n",
    );
    assert_route_protected_with(EXPO_MANIFEST, config);
}

#[test]
fn a_router_app_with_the_expo_runtime_uses_the_active_route_plugin() {
    let manifest = (
        "package.json",
        r#"{"name":"app","dependencies":{"expo":"57.0.27","expo-router":"57.0.22"}}"#,
    );
    assert_route_protected(manifest);
}

#[test]
fn a_route_is_refs_with_its_framework_use_and_cannot_be_deleted() {
    assert_route_protected(EXPO_MANIFEST);
}

fn assert_route_protected(manifest: (&str, &str)) {
    assert_route_protected_with(manifest, APP_JSON);
}

fn assert_route_protected_with(manifest: (&str, &str), config: (&str, &str)) {
    let root = workspace(&[manifest, config, ROUTE, INSTALLED_EXPO], false);
    let refs = code(root.path(), None, &["refs", "app/index.tsx#Home", "--json"]);
    let found = answer(&refs);
    assert_eq!(refs.status.code(), Some(0), "{found}");
    assert_eq!(found["value"]["references"], json!([]));
    assert_eq!(found["value"]["frameworkUses"], json!([expo_route_use()]));

    let deletion = code(root.path(), None, &["can-delete", "app/index.tsx#Home"]);
    assert_eq!(
        first_line(&deletion),
        "no: no reference to Home, and 1 framework use of it"
    );
}

/// A framework loads what a file holds when it runs, and an exported type is gone by then.
#[test]
fn a_type_that_a_route_exports_is_not_used_by_the_framework() {
    let route = (
        "app/index.tsx",
        "export type Props = { name: string };\nexport default function Home() {\n  return null;\n}\n",
    );
    let root = workspace(&[EXPO_MANIFEST, APP_JSON, INSTALLED_EXPO, route], false);

    let listed = code(root.path(), None, &["unused", "app", "--json"]);
    assert_eq!(
        super::unused::listed_unused(&answer(&listed)),
        std::collections::BTreeSet::from(["app/index.tsx#Props".to_owned()]),
        "{}",
        answer(&listed)
    );
    let deletable = code(root.path(), None, &["can-delete", "app/index.tsx#Props"]);
    assert_eq!(
        deletable.status.code(),
        Some(0),
        "{}",
        first_line(&deletable)
    );
}

#[test]
fn a_helper_outside_every_convention_is_still_deletable() {
    let root = workspace(
        &[EXPO_MANIFEST, APP_JSON, ROUTE, SOURCE, INSTALLED_EXPO],
        false,
    );
    let deletion = code(root.path(), None, &["can-delete", "src/util.ts#helper"]);
    assert_eq!(
        first_line(&deletion),
        "yes: no reference to helper in this workspace"
    );
}
