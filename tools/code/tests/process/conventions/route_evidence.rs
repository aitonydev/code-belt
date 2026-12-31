//! Framework route evidence through the live unused query and the dead-code probe.

use serde_json::json;

use super::{APP_JSON, EXPO_MANIFEST, INSTALLED_EXPO, ROUTE, SOURCE, answer, code, expo_route_use};
use crate::keys::workspace;
use crate::pinned::{pinned_fallow, pinned_fallow_version};

#[test]
fn a_framework_route_is_used_by_its_convention_and_no_declaration_in_it_is_unused() {
    let root = workspace(&[EXPO_MANIFEST, APP_JSON, ROUTE, INSTALLED_EXPO], false);
    let output = code(root.path(), None, &["unused", "app", "--json"]);
    let found = answer(&output);
    assert_eq!(output.status.code(), Some(0), "{found}");
    assert_eq!(found["kind"], "answered");
    assert_eq!(found["value"]["unused"], json!([]));
    assert_eq!(found["value"]["frameworkUses"], json!([expo_route_use()]));
    assert!(
        found["value"]["limits"]
            .as_array()
            .expect("the limits")
            .contains(&json!("framework_exports_not_listed")),
        "a framework was read, so the answer names the exports it does not list"
    );
    let probe = crate::graph::answer(
        root.path(),
        &["probe", "dead-code", "--scope", "app", "--json"],
        0,
    );
    let sites = crate::asking::list(&probe["value"]["sites"]);
    assert_eq!(sites.len(), 1);
    assert_eq!(
        sites[0]["class"],
        json!({"kind":"framework_use","framework":"expo-router"})
    );
    assert_eq!(sites[0]["file"], expo_route_use()["file"]);
    assert_eq!(sites[0]["origin"], expo_route_use()["origin"]);
}

#[test]
fn symbol_reach_includes_the_consuming_route_and_reports_a_missing_framework_source_once() {
    let route = (
        "app/index.tsx",
        "import { helper } from '../src/util';\nexport default function Home() { return helper(); }\n",
    );
    let root = workspace(
        &[EXPO_MANIFEST, APP_JSON, route, SOURCE, INSTALLED_EXPO],
        false,
    );
    let arguments = [
        "reach",
        "--symbol",
        "src/util.ts#helper",
        "--depth",
        "direct",
        "--json",
    ];
    let present = code(root.path(), None, &arguments);
    let found = answer(&present);
    assert_eq!(present.status.code(), Some(0), "{found}");
    assert_eq!(found["value"]["frameworkUses"], json!([expo_route_use()]));
    let store = tempfile::tempdir().unwrap();
    let missing = code(root.path(), Some(store.path()), &arguments);
    let partial = answer(&missing);
    assert_eq!(missing.status.code(), Some(2), "{partial}");
    assert_eq!(partial["value"]["reached"], found["value"]["reached"]);
    let gaps = partial["coverage"]["gaps"].as_array().unwrap();
    assert_eq!(gaps.len(), 1, "{gaps:?}");
    assert_eq!(gaps[0]["program"], pinned_fallow());
}

#[test]
fn reach_includes_the_convention_for_the_route_that_imports_a_changed_file() {
    let route = (
        "app/index.tsx",
        "import { helper } from '../src/util';\nexport default function Home() { return helper(); }\n",
    );
    let root = workspace(
        &[EXPO_MANIFEST, APP_JSON, route, SOURCE, INSTALLED_EXPO],
        false,
    );
    let arguments = [
        "reach",
        "--file",
        "src/util.ts",
        "--depth",
        "direct",
        "--json",
    ];
    let output = code(root.path(), None, &arguments);
    let found = answer(&output);
    assert_eq!(output.status.code(), Some(0), "{found}");
    assert_eq!(found["value"]["frameworkUses"], json!([expo_route_use()]));
    assert_eq!(
        found["value"]["reached"][0]["via"]["from"]["file"],
        "app/index.tsx"
    );

    let store = tempfile::tempdir().expect("an empty store");
    let output = code(root.path(), Some(store.path()), &arguments);
    let unavailable = answer(&output);
    assert_eq!(output.status.code(), Some(2), "{unavailable}");
    assert_eq!(unavailable["value"]["reached"], found["value"]["reached"]);
    assert_eq!(
        unavailable["coverage"]["gaps"][0]["program"],
        pinned_fallow()
    );
}

#[test]
fn a_framework_declared_in_a_workspace_member_keeps_its_route() {
    for manifests in [
        &[(
            "package.json",
            r#"{"name":"root","private":true,"workspaces":["packages/*"]}"#,
        )][..],
        &[(
            "package.json",
            r#"{"name":"root","private":true,"workspaces":{"packages":["packages/*"]}}"#,
        )][..],
        &[
            (
                "package.json",
                r#"{"name":"root","private":true,"packageManager":"pnpm@10.0.0"}"#,
            ),
            ("pnpm-workspace.yaml", "packages:\n  - packages/*\n"),
        ][..],
    ] {
        assert_next_workspace_route(manifests);
    }
}

fn assert_next_workspace_route(manifests: &[(&str, &str)]) {
    let path = "packages/site/app/page.tsx";
    let mut files = manifests.to_vec();
    files.extend([
        (
            "packages/site/package.json",
            r#"{"name":"site","private":true,"dependencies":{"next":"16.0.0"}}"#,
        ),
        (
            "node_modules/next/package.json",
            r#"{"name":"next","version":"16.0.0"}"#,
        ),
        (path, "export default function Home() { return null; }\n"),
    ]);
    let root = workspace(&files, false);
    let refs = code(
        root.path(),
        None,
        &["refs", &format!("{path}#Home"), "--json"],
    );
    let result = answer(&refs);
    assert_eq!(refs.status.code(), Some(0), "{result}");
    assert_eq!(
        result["value"]["frameworkUses"],
        json!([{
            "framework":"nextjs","file":path,
            "origin":{"source":"convention_source","program":{"name":"fallow","version":pinned_fallow_version()}}
        }])
    );
    let deletion = code(root.path(), None, &["can-delete", path, "--json"]);
    assert_eq!(deletion.status.code(), Some(1), "{deletion:?}");
    assert_eq!(
        answer(&deletion)["value"]["frameworkUses"],
        result["value"]["frameworkUses"]
    );
}

#[test]
fn an_excluded_package_does_not_require_a_workspace_framework_report() {
    for manifests in [
        &[(
            "package.json",
            r#"{"name":"root","private":true,"workspaces":["packages/*","!packages/archive"]}"#,
        )][..],
        &[
            (
                "package.json",
                r#"{"name":"root","private":true,"packageManager":"pnpm@10.0.0"}"#,
            ),
            ("pnpm-workspace.yaml", "catalog: {}\n"),
        ][..],
    ] {
        assert_no_workspace_framework(manifests);
    }
}

fn assert_no_workspace_framework(manifests: &[(&str, &str)]) {
    let mut files = manifests.to_vec();
    files.extend([
        (
            "packages/active/package.json",
            r#"{"name":"active","private":true}"#,
        ),
        ("packages/active/main.ts", "export const value = 1;\n"),
        (
            "packages/archive/package.json",
            r#"{"name":"archive","private":true,"dependencies":{"next":"16.0.0"}}"#,
        ),
    ]);
    let root = workspace(&files, false);
    let store = tempfile::tempdir().expect("a store with no Fallow");
    let output = code(
        root.path(),
        Some(store.path()),
        &["refs", "packages/active/main.ts#value", "--json"],
    );
    let found = answer(&output);
    assert_eq!(output.status.code(), Some(0), "{found}");
    assert_eq!(found["value"]["frameworkUses"], json!([]));
}

#[test]
fn a_native_route_and_an_unlisted_test_plugin_both_protect_their_files() {
    let root = workspace(
        &[
            (
                "package.json",
                r#"{"name":"routes","dependencies":{"@sveltejs/kit":"2.0.0"},"devDependencies":{"vitest":"4.0.0"}}"#,
            ),
            ("src/routes/+page.ts", "export const load = () => 1;\n"),
            ("src/helper.test.ts", "export const sample = () => 2;\n"),
        ],
        false,
    );
    for (file, name, plugin) in [
        ("src/routes/+page.ts", "load", "sveltekit"),
        ("src/helper.test.ts", "sample", "vitest"),
    ] {
        let output = code(
            root.path(),
            None,
            &["can-delete", &format!("{file}#{name}"), "--json"],
        );
        let found = answer(&output);
        assert_eq!(output.status.code(), Some(1), "{found}");
        assert_eq!(found["value"]["references"], json!([]));
        assert_eq!(found["value"]["frameworkUses"][0]["file"], file);
        assert_eq!(found["value"]["frameworkUses"][0]["framework"], plugin);
    }
}

#[test]
fn rust_reach_in_a_mixed_workspace_does_not_depend_on_a_javascript_install() {
    let root = workspace(
        &[
            (
                "Cargo.toml",
                "[package]\nname = \"leaf\"\nversion = \"0.0.0\"\nedition = \"2024\"\n",
            ),
            ("src/lib.rs", "pub fn item() {}\n"),
            EXPO_MANIFEST,
            APP_JSON,
            ROUTE,
        ],
        true,
    );
    let empty = tempfile::tempdir().expect("no installed JS tools");
    let reach = |file| {
        code(
            root.path(),
            Some(empty.path()),
            &["reach", "--file", file, "--depth", "direct", "--json"],
        )
    };
    let rust = reach("src/lib.rs");
    assert_eq!(rust.status.code(), Some(0), "{}", answer(&rust));
    let web = reach("app/index.tsx");
    assert_eq!(web.status.code(), Some(2), "{}", answer(&web));
    assert!(
        crate::asking::list(&answer(&web)["coverage"]["gaps"])
            .iter()
            .any(|gap| gap["kind"] == "evidence_source_unavailable")
    );
}

#[test]
fn missing_packages_keep_a_deletion_open_for_a_framework_that_only_fallow_knows() {
    // vitepress is a Fallow plugin that Code Belt's own list does not name; Fallow says that without
    // node_modules a plugin of an installed package stays inactive.
    let root = workspace(
        &[
            (
                "package.json",
                r#"{"name":"docs","devDependencies":{"vitepress":"1.6.0"}}"#,
            ),
            ("src/helper.ts", "export const sample = 1;\n"),
        ],
        false,
    );
    std::fs::remove_dir(root.path().join("node_modules")).expect("packages are absent");
    let output = code(
        root.path(),
        None,
        &["refs", "src/helper.ts#sample", "--json"],
    );
    let found = answer(&output);
    assert_eq!(output.status.code(), Some(2), "{found}");
    assert_eq!(
        found["coverage"]["gaps"],
        json!([{
            "kind":"evidence_source_unavailable",
            "source":"convention_source",
            "program":"node_modules",
            "install":"npm install"
        }])
    );
}

#[test]
fn a_hidden_folder_of_sources_that_fallow_skips_leaves_a_reference_answer_complete() {
    let root = workspace(
        &[
            (
                "package.json",
                r#"{"name":"api","dependencies":{"@nestjs/core":"11.0.0"}}"#,
            ),
            ("src/helper.ts", "export const sample = 1;\n"),
            (
                "src/use.ts",
                "import { sample } from './helper';\nexport const twice = sample * 2;\n",
            ),
            (
                ".hygen/generate/index.js",
                "module.exports = { prompt: () => [] };\n",
            ),
        ],
        false,
    );
    let output = code(
        root.path(),
        None,
        &["refs", "src/helper.ts#sample", "--json"],
    );
    let found = answer(&output);
    assert_eq!(output.status.code(), Some(0), "{found}");
}
