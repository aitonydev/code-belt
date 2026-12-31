use serde_json::json;

use super::*;

/// The key of the export map that reaches a file in the package of `folder`.
fn reach(folder: &str, file: &str, manifest: &Value) -> Option<String> {
    match owner(folder, file, manifest) {
        Owner::Package { reach, .. } => reach,
        Owner::Standalone => None,
    }
}

#[test]
fn an_exact_subpath_names_the_key_that_reaches_the_file() {
    let manifest = json!({
        "name": "@fix/core",
        "private": true,
        "exports": { ".": "./src/index.ts", "./*": "./src/*.ts" }
    });
    assert_eq!(
        reach("packages/core", "packages/core/src/index.ts", &manifest),
        Some(".".to_owned())
    );
}

#[test]
fn a_pattern_names_the_key_that_reaches_the_file() {
    let manifest = json!({
        "name": "@fix/core",
        "private": true,
        "exports": { ".": "./src/index.ts", "./*": "./src/*.ts" }
    });
    assert_eq!(
        reach("packages/core", "packages/core/src/unused.ts", &manifest),
        Some("./*".to_owned())
    );
}

#[test]
fn an_exact_subpath_is_read_before_a_pattern_that_also_reaches_the_file() {
    let manifest = json!({
        "name": "@fix/core",
        "exports": { "./*": "./src/*.ts", "./unused": "./src/unused.ts" }
    });
    assert_eq!(
        reach("packages/core", "packages/core/src/unused.ts", &manifest),
        Some("./unused".to_owned())
    );
}

#[test]
fn a_package_names_its_privacy_only_by_the_boolean_true() {
    let open = json!({ "name": "@fix/pub", "exports": { ".": "./src/index.ts" } });
    let text = json!({ "name": "@fix/pub", "private": "true", "exports": { ".": "./src/index.ts" } });
    let private = json!({ "name": "@fix/pub", "private": true });
    let privacy = |manifest: Value| match owner("packages/pub", "packages/pub/src/index.ts", &manifest) {
        Owner::Package { private, .. } => private,
        Owner::Standalone => true,
    };
    assert!(!privacy(open));
    assert!(!privacy(text));
    assert!(privacy(private));
}

#[test]
fn a_string_export_map_is_the_target_of_the_dot_subpath() {
    let manifest = json!({ "name": "@fix/short", "exports": "./src/index.ts" });
    assert_eq!(
        reach("packages/short", "packages/short/src/index.ts", &manifest),
        Some(".".to_owned())
    );
}

#[test]
fn a_conditional_target_reaches_its_file_under_its_subpath() {
    let manifest = json!({
        "name": "@fix/feature",
        "exports": { "./feature": { "types": "./src/a.d.ts", "import": "./src/a.ts" } }
    });
    assert_eq!(
        reach("packages/feature", "packages/feature/src/a.ts", &manifest),
        Some("./feature".to_owned())
    );
}

#[test]
fn a_fallback_list_reaches_its_file_through_any_of_its_targets() {
    let manifest = json!({
        "name": "@fix/list",
        "exports": { ".": ["./missing.ts", "./src/index.ts"] }
    });
    assert_eq!(
        reach("packages/list", "packages/list/src/index.ts", &manifest),
        Some(".".to_owned())
    );
}

#[test]
fn a_file_that_no_map_entry_reaches_has_no_key_but_keeps_its_package() {
    let manifest = json!({ "name": "@fix/core", "exports": { "./*": "./src/*.ts" } });
    assert_eq!(
        owner("packages/core", "packages/core/dist/other.js", &manifest),
        Owner::Package { name: "@fix/core".to_owned(), private: false, reach: None }
    );
    let without = json!({ "name": "@fix/core" });
    assert_eq!(
        reach("packages/core", "packages/core/src/a.ts", &without),
        None
    );
}

#[test]
fn a_pattern_needs_a_non_empty_part_to_reach_a_file() {
    let manifest = json!({ "name": "@fix/core", "exports": { "./*": "./src/*.ts" } });
    assert_eq!(
        reach("packages/core", "packages/core/src/.ts", &manifest),
        None
    );
}

#[test]
fn a_file_outside_the_folder_of_the_package_is_not_reached() {
    let manifest = json!({ "name": "@fix/core", "exports": { "./*": "./src/*.ts" } });
    assert_eq!(
        reach("packages/core", "packages/other/src/a.ts", &manifest),
        None
    );
}

#[test]
fn a_manifest_without_a_name_is_named_by_its_folder_and_the_root_by_a_dot() {
    let nameless = json!({ "exports": { "./*": "./src/*.ts" } });
    assert_eq!(
        owner("packages/tool", "packages/tool/src/i.ts", &nameless),
        Owner::Package { name: "packages/tool".to_owned(), private: false, reach: Some("./*".to_owned()) }
    );
    assert_eq!(
        owner("", "src/i.ts", &nameless),
        Owner::Package { name: ".".to_owned(), private: false, reach: Some("./*".to_owned()) }
    );
}

#[test]
fn the_root_package_reaches_a_file_from_the_root() {
    let manifest = json!({ "name": "root", "exports": { "./*": "./src/*.ts" } });
    assert_eq!(
        owner("", "src/a.ts", &manifest),
        Owner::Package { name: "root".to_owned(), private: false, reach: Some("./*".to_owned()) }
    );
}
