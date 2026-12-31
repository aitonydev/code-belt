//! Package entries qualify the native file judgment with their exact reason.

use serde_json::{Value, json};

use crate::asking::list;
use crate::graph::answer;
use crate::keys::workspace;

use super::fact;

fn private_entry(manifest: &Value, file: &str, limit: &Value) {
    let manifest = serde_json::to_string(manifest).expect("a package manifest");
    let root = workspace(
        &[
            ("package.json", &manifest),
            (file, "export const entry = 1;\n"),
        ],
        false,
    );
    let found = answer(root.path(), &["unused", file, "--json"], 0);
    assert_eq!(
        found["value"]["unusedFiles"],
        json!([fact(file)]),
        "{found}"
    );
    assert!(list(&found["value"]["limits"]).contains(limit), "{found}");
}

#[test]
fn a_private_export_map_names_the_package_and_pattern() {
    private_entry(
        &json!({"name":"entry-proof","private":true,"exports":{"./*":"./src/*.ts"}}),
        "src/entry.ts",
        &json!({"retained_by_package_exports":{"package":"entry-proof","export":"./*"}}),
    );
}

#[test]
fn a_private_main_field_names_its_entry_source() {
    private_entry(
        &json!({"name":"entry-proof","private":true,"main":"src/entry.ts"}),
        "src/entry.ts",
        &json!({"retained_by_entry":{"file":"src/entry.ts","source":"package.json main"}}),
    );
}

#[test]
fn a_private_module_field_names_its_entry_source() {
    private_entry(
        &json!({"name":"entry-proof","private":true,"module":"src/entry.ts"}),
        "src/entry.ts",
        &json!({"retained_by_entry":{"file":"src/entry.ts","source":"package.json module"}}),
    );
}

#[test]
fn a_private_default_index_names_its_entry_source() {
    private_entry(
        &json!({"name":"entry-proof","private":true}),
        "src/index.ts",
        &json!({"retained_by_entry":{"file":"src/index.ts","source":"default index"}}),
    );
}

#[test]
fn a_private_default_main_names_its_entry_source() {
    private_entry(
        &json!({"name":"entry-proof","private":true}),
        "src/main.ts",
        &json!({"retained_by_entry":{"file":"src/main.ts","source":"default index"}}),
    );
}

#[test]
fn a_public_package_gap_preserves_an_independent_confirmed_orphan() {
    let root = workspace(
        &[
            (
                "package.json",
                r#"{"name":"published-example","exports":{"./public":"./src/public.ts"}}"#,
            ),
            ("src/public.ts", "export const entry = 1;\n"),
            ("src/orphan.ts", "export const orphan = 2;\n"),
        ],
        false,
    );
    let found = answer(root.path(), &["unused", "src", "--json"], 2);
    assert_eq!(
        found["value"]["unusedFiles"],
        json!([fact("src/orphan.ts")])
    );
    assert!(
        list(&found["coverage"]["gaps"]).contains(&json!({
            "kind":"public_package_export","file":"src/public.ts","at":[],
            "package":"published-example","export":"./public"
        })),
        "{found}"
    );
}
