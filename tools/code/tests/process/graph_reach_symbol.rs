//! `reach --symbol` on the construct fixture: the files that refer to a changed symbol, from the
//! references that the key gives, and the importers of those files. The key is hand-written.

use serde_json::{Value, json};

use crate::asking::list;
use crate::graph::answer;
use crate::keys::make_fixture;
use crate::reach_reads::reached_at_depth;

/// The files that hold a reference to `greet` in the key, each at depth one by its place of
/// reference. A reference in `named.ts` itself is not listed: that file is the change.
const GREET_REFERRING: [(&str, u64); 8] = [
    ("packages/app/src/generated/client.ts", 1),
    ("packages/app/src/use-alias.ts", 1),
    ("packages/app/src/use-named.ts", 1),
    ("packages/app/src/use-namespace.ts", 1),
    ("packages/app/test/greet.test.ts", 1),
    ("packages/core/src/index.ts", 1),
    ("packages/core/src/pipeline.ts", 1),
    ("scripts/seed.ts", 1),
];

/// `reach --symbol` reads the references of `greet` from the key: the eight files that hold them,
/// each at depth one by its place of reference. Only the importers of those files follow, at
/// depth two: the importers of the declaring file are not reached, because they do not refer to
/// the symbol. The test file that refers to it is named as a test.
#[test]
fn reach_of_a_symbol_names_the_files_that_refer_to_it_and_their_dependents() {
    let root = make_fixture("typescript");
    let found = answer(
        root.path(),
        &[
            "reach",
            "--symbol",
            "packages/core/src/named.ts#greet",
            "--json",
        ],
        0,
    );
    assert_eq!(found["kind"], "answered");
    assert_eq!(found["value"]["changed"][0]["name"], json!(["greet"]));
    assert_eq!(
        found["value"]["changed"][0]["change"],
        json!({"kind": "selected"})
    );
    assert_eq!(
        found["value"]["changed"][0]["declaration"]["span"]["start"],
        json!({"line": 2, "column": 17})
    );
    let depth_two = [
        ("packages/app/src/main.ts", 2),
        ("packages/app/src/use-default.ts", 2),
        ("packages/app/src/use-star.ts", 2),
    ];
    let expected: Vec<(&str, u64)> = GREET_REFERRING.into_iter().chain(depth_two).collect();
    assert_eq!(reached_at_depth(&found), expected);
    for entry in list(&found["value"]["reached"]) {
        let by_reference = entry["via"].get("at").is_some();
        assert_eq!(by_reference, entry["depth"] == 1, "{entry}");
    }
    assert_eq!(
        found["value"]["tests"],
        json!(["packages/app/test/greet.test.ts"])
    );
}

#[test]
fn reach_of_a_symbol_with_direct_depth_stops_at_the_files_that_refer_to_it() {
    let root = make_fixture("typescript");
    let found = answer(
        root.path(),
        &[
            "reach",
            "--symbol",
            "packages/core/src/named.ts#greet",
            "--depth",
            "direct",
            "--json",
        ],
        0,
    );
    assert_eq!(reached_at_depth(&found), GREET_REFERRING);
}

/// `Counter` is referred to by one other file. Its own file refers to it too, but the declaring
/// file is the change, so it is not reached through itself.
#[test]
fn a_symbol_is_not_reached_through_its_own_declaring_file() {
    let root = make_fixture("typescript");
    let found = answer(
        root.path(),
        &[
            "reach",
            "--symbol",
            "packages/core/src/counter.ts#Counter",
            "--json",
        ],
        0,
    );
    assert_eq!(found["kind"], "answered");
    assert_eq!(
        reached_at_depth(&found),
        [("packages/app/src/use-counter.ts", 1)]
    );
    assert_eq!(found["value"]["tests"], json!([]));
}

/// `increment` is reached by a string key and by a computed name in `use-counter.ts`. The
/// references name that limit, and the reach answer must carry it as well.
#[test]
fn reach_of_a_symbol_carries_the_limits_of_its_references() {
    let root = make_fixture("typescript");
    let found = answer(
        root.path(),
        &[
            "reach",
            "--symbol",
            "packages/core/src/counter.ts#increment",
            "--json",
        ],
        0,
    );
    assert!(list(&found["value"]["limits"]).contains(&json!("computed_property_name")));
    assert_eq!(
        reached_at_depth(&found),
        [("packages/app/src/use-counter.ts", 1)]
    );
}

/// `value` is a getter and a setter: one symbol with two declarations, which `refs` answers as one.
/// The reach names both declarations as the change, and reaches the file that refers to it.
#[test]
fn reach_of_a_symbol_with_two_declarations_names_each_of_them() {
    let root = make_fixture("typescript");
    let found = answer(
        root.path(),
        &[
            "reach",
            "--symbol",
            "packages/core/src/counter.ts#value",
            "--json",
        ],
        0,
    );
    assert_eq!(found["kind"], "answered");
    let starts: Vec<&Value> = list(&found["value"]["changed"])
        .iter()
        .map(|changed| &changed["declaration"]["span"]["start"])
        .collect();
    assert_eq!(
        starts,
        [
            &json!({"line": 12, "column": 7}),
            &json!({"line": 16, "column": 7})
        ]
    );
    assert_eq!(
        reached_at_depth(&found),
        [("packages/app/src/use-counter.ts", 1)]
    );
}

/// The text of a symbol reach names the place where each file refers to the symbol. The first
/// reference of `use-named.ts` is at line 1, column 10 of the key.
#[test]
fn the_text_of_a_symbol_reach_names_each_place_of_reference() {
    let root = make_fixture("typescript");
    let output = crate::asking::code(
        root.path(),
        &["reach", "--symbol", "packages/core/src/named.ts#greet"],
    );
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let text = String::from_utf8(output.stdout).expect("text output");
    assert!(
        text.contains("  depth 1  refers to the changed symbol at ")
            && text.contains(" · packages/app/src/use-named.ts:1:10 · "),
        "{text}"
    );
    assert!(
        text.starts_with("answered: 1 changed declaration · 11 reached files"),
        "{text}"
    );
}

/// The one test that calls the function comes before the test that only imports the package.
#[test]
fn the_text_of_a_symbol_reach_gives_the_nearest_tests_first() {
    let root = crate::keys::workspace(
        &[
            ("app/__init__.py", "from .words import split as split\n"),
            (
                "app/words.py",
                "def split(text):\n    return text.split()\n",
            ),
            (
                "tests/test_all.py",
                "import app\n\n\ndef test_app():\n    assert app\n",
            ),
            (
                "tests/test_words.py",
                "from app.words import split\n\n\ndef test_split():\n    assert split('a b')\n",
            ),
        ],
        false,
    );
    let output = crate::asking::code(root.path(), &["reach", "--symbol", "app/words.py#split"]);
    let text = String::from_utf8(output.stdout).expect("text output");
    assert!(
        text.contains("tests, the nearest first:\n  depth 1  tests/test_words.py\n  depth 2  tests/test_all.py\n"),
        "{text}"
    );
}
