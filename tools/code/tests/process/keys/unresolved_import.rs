//! A partially installed workspace can leave a named import without a resolved module.

use super::*;

const SOLE: &str = "packages/core/src/sole.ts";
const CONSUMER: &str = "packages/app/src/sole-call.ts";
const TARGET: &str = "packages/core/src/sole.ts#onlyThroughPackage";

fn partial_install() -> TempDir {
    assert_pinned_tsrs();
    let root = make_fixture("typescript");
    std::fs::remove_file(root.path().join("node_modules/@fix/core")).expect("remove the core link");
    assert!(root.path().join("node_modules").is_dir());
    std::fs::write(
        root.path().join(SOLE),
        "export function onlyThroughPackage() { return 1; }\n",
    )
    .expect("the sole export");
    std::fs::write(
        root.path().join(CONSUMER),
        "import { onlyThroughPackage } from '@fix/core/sole';\nexport const value = onlyThroughPackage();\n",
    )
    .expect("the sole consumer");
    root
}

fn has_unresolved_gap(answer: &Value, expected: &Value) -> bool {
    list(&answer["coverage"]["gaps"]).iter().any(|gap| {
        gap["kind"] == "unresolved_import"
            && gap["file"] == CONSUMER
            && gap["specifier"] == "@fix/core/sole"
            && gap["at"] == *expected
    })
}

fn has_unresolved_import(answer: &Value) {
    assert_eq!(answer["kind"], "incomplete", "{answer}");
    let expected = json!([
        { "line": 1, "column": 10 },
        { "line": 2, "column": 22 }
    ]);
    assert!(has_unresolved_gap(answer, &expected), "{answer}");
}

#[test]
fn unresolved_import_leaves_refs_incomplete() {
    let root = partial_install();
    let answer = outcome(root.path(), "refs", TARGET, &[], 2);
    has_unresolved_import(&answer);
    assert!(references(&answer["value"]).is_empty());
    assert!(others_with(&answer["value"], "other_symbol").is_empty());
}

#[test]
fn unresolved_import_finds_a_quoted_name_imported_under_an_alias() {
    let root = partial_install();
    std::fs::write(
        root.path().join(CONSUMER),
        "import { \"onlyThroughPackage\" as only } from '@fix/core/sole';\nexport const value = only();\n",
    )
    .expect("an aliased import of the name");
    let answer = outcome(root.path(), "refs", TARGET, &[], 2);
    assert_eq!(answer["kind"], "incomplete");
    assert_eq!(
        answer["coverage"]["gaps"],
        json!([{
            "kind": "unresolved_import",
            "file": CONSUMER,
            "specifier": "@fix/core/sole",
            "at": [{ "line": 1, "column": 11 }]
        }])
    );
}

#[test]
fn unresolved_named_reexport_keeps_the_answer_incomplete() {
    let root = partial_install();
    std::fs::write(
        root.path().join(CONSUMER),
        "export { onlyThroughPackage } from '@fix/core/sole';\n",
    )
    .expect("a named re-export of the missing package");
    let answer = outcome(root.path(), "refs", TARGET, &[], 2);
    assert_eq!(answer["kind"], "incomplete", "{answer}");
    assert_eq!(
        answer["coverage"]["gaps"],
        json!([{
            "kind": "unresolved_import",
            "file": CONSUMER,
            "specifier": "@fix/core/sole",
            "at": [{ "line": 1, "column": 10 }]
        }])
    );
}

#[test]
fn unresolved_type_import_keeps_the_answer_incomplete() {
    let root = partial_install();
    std::fs::write(
        root.path().join(CONSUMER),
        "import type { onlyThroughPackage } from '@fix/core/sole';\nexport type Value = onlyThroughPackage;\n",
    )
    .expect("a type-only import from the missing package");
    let answer = outcome(root.path(), "refs", TARGET, &[], 2);
    assert_eq!(answer["kind"], "incomplete", "{answer}");
    let expected = json!([
        { "line": 1, "column": 15 },
        { "line": 2, "column": 21 }
    ]);
    assert!(has_unresolved_gap(&answer, &expected), "{answer}");
}

#[test]
fn unresolved_star_reexport_never_permits_deletion() {
    let root = partial_install();
    std::fs::write(
        root.path().join(CONSUMER),
        "export * from '@fix/core/sole';\n",
    )
    .expect("a star re-export of the target module");
    let answer = outcome(root.path(), "can-delete", TARGET, &[], 2);
    assert_eq!(answer["kind"], "incomplete", "{answer}");
    let expected = json!([{ "line": 1, "column": 16 }]);
    assert!(has_unresolved_gap(&answer, &expected), "{answer}");
}

#[test]
fn unresolved_dynamic_import_does_not_permit_deletion() {
    let root = partial_install();
    std::fs::write(
        root.path().join(CONSUMER),
        "export const value = import('@fix/core/sole').then(module => module.onlyThroughPackage());\n",
    )
    .expect("a dynamic import of the target module");
    let answer = outcome(root.path(), "can-delete", TARGET, &[], 2);
    assert_eq!(answer["kind"], "incomplete", "{answer}");
}

#[test]
fn unresolved_import_keeps_the_declaration_out_of_unused() {
    let root = partial_install();
    let answer = outcome(root.path(), "unused", SOLE, &[], 2);
    has_unresolved_import(&answer);
    assert_eq!(answer["coverage"]["population"], 1);
    assert!(crate::unused::listed_unused(&answer).is_empty());
}

#[test]
fn unresolved_import_never_permits_deletion() {
    let root = partial_install();
    let answer = outcome(root.path(), "can-delete", TARGET, &[], 2);
    has_unresolved_import(&answer);
    let printed = code(root.path(), &["can-delete", TARGET]);
    assert_eq!(printed.status.code(), Some(2));
    let printed = stdout(&printed);
    assert!(printed.starts_with("neither: "), "{printed}");
    assert!(
        printed.contains("has an unresolved import \"@fix/core/sole\""),
        "{printed}"
    );
}

#[test]
fn unresolved_import_control_with_the_link_present_preserves_the_key() {
    let root = partial_install();
    std::os::unix::fs::symlink(
        "../../packages/core",
        root.path().join("node_modules/@fix/core"),
    )
    .expect("restore the core link");
    let answer = cannot_delete(root.path(), TARGET);
    assert_eq!(
        references(&answer["value"]),
        BTreeSet::from([format!("{CONSUMER}:1:10"), format!("{CONSUMER}:2:22"),])
    );

    let key = FixtureKey::read("typescript");
    let symbol = key_symbol(&key.key, "T01");
    let target = key.target(symbol);
    let answer = outcome(root.path(), "refs", &target, &[], 0);
    assert_eq!(answer["kind"], "answered");
    assert_as_keyed(
        &target,
        &FixtureKey::expected(symbol),
        &FixtureKey::observed(symbol, &answer),
    );

    let file = "packages/core/src/unused.ts";
    let answer = outcome(root.path(), "unused", file, &[], 0);
    assert_eq!(answer["kind"], "answered");
    assert!(crate::unused::listed_unused(&answer).contains(&format!("{file}#unusedPrivate")));
}

#[test]
fn unresolved_import_control_preserves_a_resolved_same_name_import() {
    assert_pinned_tsrs();
    let root = make_fixture("typescript");
    std::fs::write(
        root.path().join("packages/app/src/other.ts"),
        "export const greet = (name: string) => name;\n",
    )
    .expect("another declaration");
    std::fs::write(
        root.path().join("packages/app/src/other-import.ts"),
        "import { greet } from './other';\nimport { unrelated } from './missing';\nexport const tried = greet('fay');\n",
    )
    .expect("a resolved import beside an unrelated unresolved import");
    let answer = outcome(
        root.path(),
        "refs",
        "packages/core/src/named.ts#greet",
        &[],
        0,
    );
    assert_eq!(answer["kind"], "answered");
    for (line, column) in [(1, 10), (3, 22)] {
        let site = format!("packages/app/src/other-import.ts:{line}:{column}");
        let other = list(&answer["value"]["others"])
            .iter()
            .find(|other| place(&other["span"]) == site)
            .expect("the occurrence of the resolved import");
        assert_eq!(other["verdict"]["kind"], "other_symbol", "{other}");
        assert_eq!(
            place(&other["verdict"]["declaredAt"]),
            "packages/app/src/other.ts:1:14"
        );
    }
}

#[test]
fn an_escaped_binding_from_a_missing_package_prevents_false_absence() {
    let root = partial_install();
    for (spelling, column) in [
        (r"\u006fnlyThroughPackage", 10),
        (r#""\x6fnlyThroughPackage""#, 11),
    ] {
        std::fs::write(
            root.path().join(CONSUMER),
            format!("import {{ {spelling} as run }} from '@fix/core/sole';\nrun();\n"),
        )
        .expect("write an escaped import");
        for (operation, options) in [("refs", &["--expect", "none"][..]), ("can-delete", &[][..])] {
            let found = outcome(root.path(), operation, TARGET, options, 2);
            assert!(
                has_unresolved_gap(&found, &json!([{"line":1,"column":column}])),
                "{found}"
            );
        }
    }
}

#[test]
fn an_unrelated_escape_does_not_fabricate_an_import() {
    let root = partial_install();
    std::fs::write(
        root.path().join(CONSUMER),
        r"import { \u006fther } from '@fix/core/sole'; other();",
    )
    .expect("write an unrelated binding");
    let found = outcome(root.path(), "refs", TARGET, &["--expect", "none"], 0);
    assert!(references(&found["value"]).is_empty(), "{found}");
}

#[test]
fn an_escaped_spelling_keeps_its_source_span_and_only_the_local_alias() {
    let root = workspace(
        &[
            ("source.ts", "export function render() {}\n"),
            (
                "call.ts",
                r#"import { r\u0065nder as run } from "./source"; run();"#,
            ),
        ],
        false,
    );
    let found = outcome(root.path(), "refs", "source.ts#render", &[], 0);
    let sites = list(&found["value"]["references"]);
    assert_eq!(sites.len(), 3, "{found}");
    assert_eq!(sites[0]["span"]["start"]["column"], 10);
    assert_eq!(sites[0]["span"]["end"]["column"], 21);
    assert!(sites[0]["alias"].is_null(), "{found}");
    assert_eq!(sites[1]["alias"], "run");
    assert_eq!(sites[2]["alias"], "run");
}
