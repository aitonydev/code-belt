//! Line-level cases: a call, a use, two symbols with one name and the names of a statement.

use super::*;

#[test]
fn a_call_and_a_write_at_the_start_of_a_line_are_references() {
    let root = workspace(
        &[
            (
                "src/top.ts",
                "export function lonelyTop(): number {\n  return 1;\n}\nlonelyTop();\n",
            ),
            (
                "src/assign.ts",
                "export let counterTop = 0;\ncounterTop = 3;\n",
            ),
        ],
        true,
    );
    let cases: Vec<(String, String, String)> = serde_json::from_str(include_str!("../../fixtures/top-line-uses.json")).unwrap();
    for (target, declared, used) in cases {
        let target = target.as_str();
        // The first build said yes to both: it took a name at the start of a line for a
        // declaration.
        let answer = cannot_delete(root.path(), target);
        assert_eq!(
            references(&answer["value"]),
            BTreeSet::from([used]),
            "{target}"
        );
        assert_eq!(
            others(&answer["value"]),
            BTreeMap::from([(declared, "declaration".to_owned())]),
            "{target}"
        );
    }
}

#[test]
fn a_use_alone_on_a_line_and_an_object_key_are_no_declarations() {
    let root = workspace(
        &[
            (
                "src/args.ts",
                "export const argTop = 1;\nexport const list = [\n  argTop,\n];\n",
            ),
            (
                "src/object.ts",
                "export function keyTop(): number {\n  return 1;\n}\nexport const table = {\n  keyTop: keyTop(),\n};\n",
            ),
        ],
        true,
    );
    // The first build refused both as ambiguous.
    let answer = outcome(root.path(), "refs", "src/args.ts#argTop", &[], 0);
    assert_eq!(
        references(&answer["value"]),
        BTreeSet::from(["src/args.ts:3:3".to_owned()])
    );
    let answer = outcome(root.path(), "refs", "src/object.ts#keyTop", &[], 0);
    assert_eq!(
        references(&answer["value"]),
        BTreeSet::from(["src/object.ts:5:11".to_owned()])
    );
    assert_eq!(
        others(&answer["value"]),
        BTreeMap::from([
            ("src/object.ts:1:17".to_owned(), "declaration".to_owned()),
            ("src/object.ts:5:3".to_owned(), "other_symbol".to_owned()),
        ])
    );
}

#[test]
fn two_symbols_with_one_name_are_refused_and_a_line_selects_one() {
    let root = workspace(
        &[(
            "src/two.ts",
            "export function first(): number {\n  const sameLocal = 1;\n  return sameLocal;\n}\nexport function second(): number {\n  const sameLocal = 2;\n  return sameLocal + sameLocal;\n}\n",
        )],
        true,
    );
    let refused = outcome(root.path(), "refs", "src/two.ts#sameLocal", &[], 3);
    assert_eq!(refused["refusal"]["kind"], "target_ambiguous");
    let declared: Vec<String> = list(&refused["refusal"]["declarations"])
        .iter()
        .map(place)
        .collect();
    assert_eq!(declared, ["src/two.ts:2:9", "src/two.ts:6:9"]);

    let answer = outcome(
        root.path(),
        "refs",
        "src/two.ts#sameLocal",
        &["--line", "6"],
        0,
    );
    assert_eq!(answer["kind"], "answered");
    assert_eq!(
        references(&answer["value"]),
        BTreeSet::from(["src/two.ts:7:10".to_owned(), "src/two.ts:7:22".to_owned()])
    );
    assert_eq!(
        others(&answer["value"]),
        BTreeMap::from([
            ("src/two.ts:2:9".to_owned(), "other_symbol".to_owned()),
            ("src/two.ts:3:10".to_owned(), "other_symbol".to_owned()),
            ("src/two.ts:6:9".to_owned(), "declaration".to_owned()),
        ])
    );
    // No symbol with the name is declared on line 3.
    let not_there = outcome(
        root.path(),
        "refs",
        "src/two.ts#sameLocal",
        &["--line", "3"],
        3,
    );
    assert_eq!(not_there["refusal"]["kind"], "symbol_not_found");
}

#[test]
fn every_name_of_one_statement_is_a_target_and_an_imported_name_is_not() {
    let root = workspace(
        &[
            (
                "src/multi.ts",
                "export const firstOfTwo = 1, secondOfTwo = 2;\nexport const sum = firstOfTwo + secondOfTwo;\n",
            ),
            (
                "src/shape.ts",
                "export interface Shape {\n  side: number;\n}\n",
            ),
            (
                "src/use.ts",
                "import type { Shape } from './shape';\nexport const unit: Shape = { side: 1 };\n",
            ),
        ],
        true,
    );
    // The first build did not find the second name.
    let answer = outcome(root.path(), "refs", "src/multi.ts#secondOfTwo", &[], 0);
    assert_eq!(
        references(&answer["value"]),
        BTreeSet::from(["src/multi.ts:2:33".to_owned()])
    );
    assert_eq!(
        others(&answer["value"]),
        BTreeMap::from([("src/multi.ts:1:30".to_owned(), "declaration".to_owned())])
    );
    // The first build took the import for a declaration of the file that imports.
    let refused = outcome(root.path(), "refs", "src/use.ts#Shape", &[], 3);
    assert_eq!(
        refused["refusal"],
        json!({ "kind": "symbol_not_found", "file": "src/use.ts", "name": ["Shape"] })
    );
    // In the file that declares it, the import and the use are its references.
    let answer = outcome(root.path(), "refs", "src/shape.ts#Shape", &[], 0);
    assert_eq!(
        references(&answer["value"]),
        BTreeSet::from(["src/use.ts:1:15".to_owned(), "src/use.ts:2:20".to_owned()])
    );
}
