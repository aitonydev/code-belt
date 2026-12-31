//! The call chains of `refs` and `uses`, with the built executable. At depth one each case equals
//! the construct key. Each deeper level follows the fixture sources that the test names, written
//! out by hand. Small cases of their own hold a cycle, an incomplete step and the refusals.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::json;

use super::key::assert_calls;
use super::*;

/// The name of a node of a chain, as the text form names it.
fn label(node: &Value) -> String {
    match node["kind"].as_str() {
        Some("declaration") => list(&node["name"])
            .iter()
            .map(text)
            .collect::<Vec<_>>()
            .join("."),
        Some("module") => format!("<module> {}", text(&node["file"])),
        _ => text(&node["spelling"]).to_owned(),
    }
}

/// The labels of the asked declarations of a level.
fn asked(level: &Value) -> BTreeSet<String> {
    list(&level["asked"]).iter().map(label).collect()
}

/// The links of a level, each label with its status.
fn links(level: &Value) -> BTreeMap<String, String> {
    list(&level["links"])
        .iter()
        .map(|link| {
            (
                label(&link["node"]),
                text(&link["status"]["kind"]).to_owned(),
            )
        })
        .collect()
}

/// `file:line:column` of the start of each site of a link.
fn sites(link: &Value) -> BTreeSet<String> {
    list(&link["sites"]).iter().map(place).collect()
}

fn chain_of(outcome: &Value) -> &Value {
    &outcome["value"]["chain"]
}

#[test]
fn depth_one_callers_equal_the_construct_key() {
    let root = make_fixture("typescript");
    let key = read_json("typescript", "key.json");
    let cases: Vec<&str> = ["T01", "T15", "T20", "T22"].to_vec();
    let mut passed = 0;
    for id in &cases {
        let symbol = key_symbol(&key, id);
        let target = key_target(symbol);
        let answer = outcome(
            root.path(),
            "refs",
            &target,
            &["--usage", "call", "--depth", "1"],
            0,
        );
        assert_eq!(answer["kind"], "answered", "{id}");
        assert!(
            answer["value"].get("chain").is_none(),
            "{id}: depth one is the one-level answer"
        );
        let calls: Vec<&Value> = list(&answer["value"]["references"]).iter().collect();
        assert_calls(&key, symbol, &calls);
        passed += 1;
    }
    assert_eq!(
        (cases.len(), passed),
        (4, 4),
        "every case of the key ran and passed"
    );
}

#[test]
fn depth_one_callees_equal_the_construct_key() {
    let root = make_fixture("typescript");
    let key = read_json("typescript", "key.json");
    let cases = ["runPipeline", "welcome", "chorus"];
    for name in cases {
        let expected = &key["callees"][name];
        let target = format!("{}#{name}", text(&expected["file"]));
        let answer = outcome(
            root.path(),
            "uses",
            &target,
            &["--usage", "call", "--depth", "1"],
            0,
        );
        assert!(answer["value"].get("chain").is_none(), "{name}: one level");
        let items = list(&answer["value"]["uses"]);
        // The key names a member by its own name, as the one-level test of `uses` does.
        let user = workspace_names(items.iter());
        let builtin: BTreeSet<String> = items
            .iter()
            .filter(|item| {
                list(&item["targets"])
                    .iter()
                    .any(|target| target["kind"] == "external")
            })
            .map(|item| text(&item["spelling"]).to_owned())
            .collect();
        assert_eq!(user, key_names(expected, "user"), "{name}: user callees");
        assert_eq!(
            builtin,
            key_names(expected, "builtin"),
            "{name}: built-in callees"
        );
    }
}

/// The answer of `refs` into `greet` at depth two, asked of the fixture that `root` holds.
fn greet_depth_two(root: &Path) -> Value {
    let answer = outcome(
        root,
        "refs",
        "packages/core/src/named.ts#greet",
        &["--usage", "call", "--depth", "2"],
        0,
    );
    assert_eq!(answer["kind"], "answered");
    answer
}

/// The depth-two chain into `greet`, written out from the sources:
/// - Level 1 asks `greet` (named.ts:2). `runPipeline` calls it at pipeline.ts:12:10; `welcome` calls
///   it at use-named.ts:4:10 and, as `salute`, at 4:25; `welcomeTwice` at 8:10 and 8:23; `testGreet`
///   at greet.test.ts:5:10. Four top-level calls are `<module>`, which is a leaf.
/// - Level 2 asks the four declarations that walk: `welcome`, `welcomeTwice`, `testGreet`
///   (greet.test.ts:4) and `runPipeline` (pipeline.ts:9). Nothing calls `welcome` or `welcomeTwice`.
///   `main` calls `runPipeline` at main.ts:4:10, and it is the last level, so it is not walked.
///   `testGreet` calls `runPipeline` at greet.test.ts:5:38; it is already in the chain.
#[test]
fn a_depth_two_chain_into_greet_follows_the_sources() {
    let root = make_fixture("typescript");
    let answer = greet_depth_two(root.path());
    let chain = chain_of(&answer);
    let levels = list(&chain["levels"]);
    assert_eq!(levels.len(), 2, "two levels");
    assert_eq!(levels[0]["depth"], 1);
    assert_eq!(levels[1]["depth"], 2);
    assert_eq!(asked(&levels[0]), BTreeSet::from(["greet".to_owned()]));
    assert_eq!(
        asked(&levels[1]),
        BTreeSet::from([
            "runPipeline".to_owned(),
            "testGreet".to_owned(),
            "welcome".to_owned(),
            "welcomeTwice".to_owned(),
        ]),
        "level 2 asks the four declarations that walk"
    );
    let first = links(&levels[0]);
    assert_eq!(
        first.len(),
        8,
        "four declarations that walk, and four top-level calls"
    );
    assert_eq!(first["runPipeline"], "walk");
    assert_eq!(first["<module> packages/app/src/use-alias.ts"], "leaf");
    let second = links(&levels[1]);
    assert_eq!(
        second,
        BTreeMap::from([
            ("main".to_owned(), "walk".to_owned()),
            ("testGreet".to_owned(), "cycle".to_owned()),
        ])
    );
    assert_eq!(chain["end"], json!({"kind":"at_depth","depth":2}));
}

/// The place of each call into `main` and `testGreet` at level two, and the declaration that walks
/// into each of them.
#[test]
fn a_depth_two_chain_into_greet_names_the_place_and_the_walk_of_each_call() {
    let root = make_fixture("typescript");
    let answer = greet_depth_two(root.path());
    let levels = list(&chain_of(&answer)["levels"]);
    let main = list(&levels[1]["links"])
        .iter()
        .find(|link| label(&link["node"]) == "main")
        .expect("main");
    assert_eq!(
        sites(main),
        BTreeSet::from(["packages/app/src/main.ts:4:10".to_owned()])
    );
    assert_eq!(
        main["from"],
        json!([{"kind":"declaration","file":"packages/core/src/pipeline.ts","name":["runPipeline"],"line":9}])
    );
    let again = list(&levels[1]["links"])
        .iter()
        .find(|link| label(&link["node"]) == "testGreet")
        .expect("testGreet");
    assert_eq!(
        sites(again),
        BTreeSet::from(["packages/app/test/greet.test.ts:5:38".to_owned()])
    );
}

#[test]
fn the_text_form_shows_the_chain_as_an_indented_tree() {
    let root = make_fixture("typescript");
    let output = code(
        root.path(),
        &[
            "refs",
            "packages/core/src/named.ts#greet",
            "--usage",
            "call",
            "--depth",
            "2",
        ],
    );
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let lines: Vec<String> = stdout(&output).lines().map(str::to_owned).collect();
    assert!(
        lines.contains(&"callers, outwards: level 1 asked 1 declaration · level 2 asked 4 declarations".to_owned()),
        "{lines:#?}"
    );
    assert!(
        lines.contains(&"  greet (packages/core/src/named.ts:2)".to_owned()),
        "{lines:#?}"
    );
    assert!(
        lines.contains(
            &"    runPipeline (packages/core/src/pipeline.ts:9)  1 call: packages/core/src/pipeline.ts:12:10".to_owned()
        ),
        "{lines:#?}"
    );
    assert!(lines.contains(&"        main (packages/app/src/main.ts:3)  1 call: packages/app/src/main.ts:4:10 · not walked: the chain stops at depth 2".to_owned()), "{lines:#?}");
    assert!(lines.contains(&"        testGreet (packages/app/test/greet.test.ts:4)  1 call: packages/app/test/greet.test.ts:5:38 · already in the chain".to_owned()), "{lines:#?}");
    assert!(
        lines.contains(&"the chain stops at depth 2, and its last level has callers that it does not walk".to_owned()),
        "{lines:#?}"
    );
}

#[test]
fn a_depth_two_chain_out_of_run_pipeline_follows_the_callees_of_its_callees() {
    let root = make_fixture("typescript");
    let answer = outcome(
        root.path(),
        "uses",
        "packages/core/src/pipeline.ts#runPipeline",
        &["--usage", "call", "--depth", "2"],
        0,
    );
    assert_eq!(answer["kind"], "answered");
    let levels = list(&chain_of(&answer)["levels"]).to_vec();
    assert_eq!(
        asked(&levels[1]),
        BTreeSet::from(["identity", "greet", "parse", "selfOnly"].map(str::to_owned))
    );
    assert_eq!(
        links(&levels[1]),
        BTreeMap::from([
            ("Number".to_owned(), "leaf".to_owned()),
            ("String".to_owned(), "leaf".to_owned()),
        ]),
        "parse calls Number and String, which lie outside the workspace"
    );
    let number = list(&levels[1]["links"])
        .iter()
        .find(|link| label(&link["node"]) == "Number")
        .expect("Number");
    assert_eq!(
        sites(number),
        BTreeSet::from(["packages/core/src/parse.ts:4:38".to_owned()])
    );
    assert_eq!(chain_of(&answer)["end"], json!({"kind":"exhausted"}));
}

/// Two functions that call each other: `ping` calls `pong`, and `pong` calls `ping`. The chain
/// into `ping` marks `ping` as a cycle at the second level, and does not walk it again.
#[test]
fn two_functions_that_call_each_other_give_a_cycle_that_is_marked_and_not_walked() {
    let source = "export function ping(n: number): number {\n  return n > 0 ? pong(n - 1) : 0;\n}\n\nexport function pong(n: number): number {\n  return ping(n);\n}\n";
    let root = workspace(&[("src/cycle.ts", source)], true);
    let answer = outcome(
        root.path(),
        "refs",
        "src/cycle.ts#ping",
        &["--usage", "call", "--depth", "3"],
        0,
    );
    assert_eq!(answer["kind"], "answered", "{answer}");
    let levels = list(&chain_of(&answer)["levels"]).to_vec();
    assert_eq!(
        levels.len(),
        2,
        "ping, then pong; ping is the cycle of the second level"
    );
    assert_eq!(
        links(&levels[0]),
        BTreeMap::from([("pong".to_owned(), "walk".to_owned())])
    );
    assert_eq!(
        links(&levels[1]),
        BTreeMap::from([("ping".to_owned(), "cycle".to_owned())])
    );
    // `pong` calls `ping` at line 6, column 10; `ping` calls `pong` at line 2, column 18.
    let level_one_link = list(&levels[0]["links"])[0].clone();
    assert_eq!(
        sites(&level_one_link),
        BTreeSet::from(["src/cycle.ts:6:10".to_owned()])
    );
    let level_two_link = list(&levels[1]["links"])[0].clone();
    assert_eq!(
        sites(&level_two_link),
        BTreeSet::from(["src/cycle.ts:2:18".to_owned()])
    );
    assert_eq!(chain_of(&answer)["end"], json!({"kind":"exhausted"}));
}

/// `parse.ts` cannot be read, so the step that asks `identity` cannot say who calls it. The chain
/// is incomplete, and it names that step with its depth.
#[test]
#[cfg(unix)]
fn a_step_that_is_not_answered_in_full_makes_the_chain_incomplete_and_names_the_step() {
    use std::os::unix::fs::PermissionsExt;
    let root = make_fixture("typescript");
    let unreadable = root.path().join("packages/core/src/parse.ts");
    std::fs::set_permissions(&unreadable, std::fs::Permissions::from_mode(0o000)).expect("make parse.ts unreadable");
    let answer = outcome(
        root.path(),
        "uses",
        "packages/core/src/pipeline.ts#runPipeline",
        &["--usage", "call", "--depth", "2"],
        2,
    );
    assert_eq!(answer["kind"], "incomplete", "{answer}");
    let gaps = list(&answer["coverage"]["gaps"]).to_vec();
    let named: Vec<&Value> = gaps
        .iter()
        .filter(|gap| gap["kind"] == "chain_step")
        .collect();
    assert!(
        named.iter().any(|gap| gap["depth"] == 2
            && gap["file"] == "packages/core/src/generic.ts"
            && list(&gap["name"]).iter().map(text).collect::<Vec<_>>() == ["identity"]),
        "the step that asks identity is named at depth 2: {gaps:#?}"
    );
    assert!(
        gaps.iter()
            .any(|gap| gap["kind"] == "unreadable_file" && gap["file"] == "packages/core/src/parse.ts"),
        "the unreadable file is a gap of the chain: {gaps:#?}"
    );
}

#[test]
fn a_depth_above_the_bound_is_refused_by_name_with_the_bound() {
    let root = make_fixture("typescript");
    let answer = outcome(
        root.path(),
        "refs",
        "packages/core/src/named.ts#greet",
        &["--usage", "call", "--depth", "6"],
        3,
    );
    assert_eq!(
        answer,
        json!({"kind":"refused","refusal":{"kind":"chain_depth_above_bound","depth":6,"bound":5}})
    );
}

#[test]
fn a_depth_without_the_call_usage_is_refused_by_name() {
    let root = make_fixture("typescript");
    let without = outcome(
        root.path(),
        "refs",
        "packages/core/src/named.ts#greet",
        &["--depth", "2"],
        3,
    );
    assert_eq!(
        without,
        json!({"kind":"refused","refusal":{"kind":"chain_needs_call_usage","depth":2}})
    );
    let other = outcome(
        root.path(),
        "refs",
        "packages/core/src/named.ts#greet",
        &["--usage", "construct", "--depth", "2"],
        3,
    );
    assert_eq!(other, without);
}

#[test]
fn a_depth_of_zero_is_a_usage_error_of_the_grammar() {
    let root = make_fixture("typescript");
    let output = code(
        root.path(),
        &[
            "refs",
            "packages/core/src/named.ts#greet",
            "--usage",
            "call",
            "--depth",
            "0",
        ],
    );
    assert_eq!(output.status.code(), Some(64), "{output:?}");
}
