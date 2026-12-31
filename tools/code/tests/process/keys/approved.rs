//! The approved answer for `makeStore`, element by element, with its head and its end.

use super::*;

#[test]
fn the_approved_example_has_all_sixteen_places() {
    assert_pinned_tsrs();
    let root = make_fixture("approved-example");
    let key = FixtureKey::read("approved-example");
    let symbol = &key.key["symbols"][0];
    let target = key.target(symbol);
    let answer = outcome(root.path(), "refs", &target, &[], 0);
    assert_eq!(answer["kind"], "answered");
    let expected = FixtureKey::expected(symbol);
    assert_eq!(list(&expected["references"]).len(), 16);
    assert_as_keyed(&target, &expected, &FixtureKey::observed(symbol, &answer));
}

/// The approved answer for `makeStore` (`approved-example/approved-answer.txt`), element by
/// element (rules R7, R8, R9, R13). Each row is read from the approved answer and from the
/// sources of the fixture by hand: the places are those of `key.json`; the role is the group of
/// the approved answer (the script that no project owns is tooling by the path rule); the
/// usage is its word (`import`, `import as build`, `local alias binding`, `call`, `call through
/// build`, `re-export`); the holder is its bracket (`run(): string [lines 3–7]`, `viaString
/// initializer`, `legacy() [lines 5–7]`, `generatedClient`, `report`). The two calls that the
/// approved answer left unchecked are held by `s` and by nothing; those were read off the files.
#[test]
fn the_approved_answer_holds_element_by_element() {
    let root = make_fixture("approved-example");
    let answer = outcome(
        root.path(),
        "refs",
        "packages/core/src/store.ts#makeStore",
        &[],
        0,
    );
    let value = &answer["value"];
    let got: Vec<Value> = list(&value["references"])
        .iter()
        .map(|reference| {
            let holder = &reference["holder"];
            json!([
                place(&reference["span"]),
                reference["role"],
                reference["usage"],
                reference["alias"],
                (!holder.is_null()).then(|| json!([
                    holder["name"].as_array().and_then(|name| name.last()),
                    holder["lines"]["first"],
                    holder["lines"]["last"],
                ])),
            ])
        })
        .collect();
    let wanted: Vec<Value> = ROWS
        .iter()
        .map(|(at, role, usage, alias, holder)| {
            json!([
                at,
                role,
                usage,
                alias,
                holder.map(|(name, first, last)| json!([name, first, last]))
            ])
        })
        .collect();
    assert_eq!(got, wanted);
}

/// The head and the end of the approved answer for `makeStore`: R4, the symbol first, and R13,
/// what a change must take care of. Read off the approved answer: `makeStore(): Store —
/// exported function`, `definition: packages/core/src/store.ts:12:36–45`, `body: lines 12–14`,
/// and `Rename considerations: barrel export, alias build, generated source`.
#[test]
fn the_approved_answer_opens_with_the_symbol_and_ends_with_what_a_change_must_take_care_of() {
    let root = make_fixture("approved-example");
    let answer = outcome(
        root.path(),
        "refs",
        "packages/core/src/store.ts#makeStore",
        &[],
        0,
    );
    let value = &answer["value"];
    // R4: makeStore(): Store, an exported function, defined at 12:36, body on lines 12–14.
    let shown = &list(&value["shown"])[0];
    assert_eq!(
        (
            &shown["kind"],
            &shown["exported"],
            place(&shown["span"]),
            &shown["lines"]
        ),
        (
            &json!("function"),
            &json!(true),
            "packages/core/src/store.ts:12:36".to_owned(),
            &json!({"first": 12, "last": 14})
        )
    );
    // R13: the barrel export, the alias build and the generated source.
    let take_care: Vec<(String, String)> = list(&value["takeCare"])
        .iter()
        .map(|item| {
            let about = item
                .get("at")
                .map_or_else(|| text(&item["file"]).to_owned(), place);
            (text(&item["kind"]).to_owned(), about)
        })
        .collect();
    assert_eq!(
        take_care,
        [
            (
                "alias".to_owned(),
                "packages/app/src/dynamic.ts:1:50".to_owned()
            ),
            (
                "generated_file".to_owned(),
                "packages/core/src/generated/api.gen.ts".to_owned()
            ),
            (
                "re_export".to_owned(),
                "packages/core/src/index.ts:1:38".to_owned()
            ),
        ]
    );
}
