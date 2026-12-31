//! Member cases: a binding that takes a property out of an object, and a method that implements an interface.

use super::*;

#[test]
fn calls_follow_the_forwarded_value_across_files_but_stop_at_a_wrapper_or_shadow() {
    let root = workspace(
        &[
            (
                "src/core.ts",
                "export function act() {}\nexport function unrelated() {}\n",
            ),
            (
                "src/api.ts",
                "import { act as handler, unrelated } from './core';\nexport const api = { run: handler };\nconst other = { run: unrelated };\nexport function via() { api.run(); other.run(); }\nexport function wrapped() { handler(); }\n",
            ),
            (
                "src/view.ts",
                "import { api as facade, wrapped } from './api';\nexport function view() { facade.run(); wrapped(); }\nexport function shadow(facade: {run(): void}) { facade.run(); }\n",
            ),
        ],
        false,
    );
    let reply = outcome(
        root.path(),
        "refs",
        "src/core.ts#act",
        &["--usage", "call"],
        0,
    );
    assert_eq!(
        references(&reply["value"]),
        BTreeSet::from([
            "src/api.ts:4:29".to_owned(),
            "src/api.ts:5:29".to_owned(),
            "src/view.ts:2:33".to_owned(),
        ]),
        "{reply}"
    );
}

#[test]
fn a_renamed_export_in_an_inferred_project_reaches_its_caller() {
    let root = workspace(
        &[
            (
                "src/api.ts",
                "function serve() {}\nexport { serve as handle };\n",
            ),
            (
                "src/use.ts",
                "import { handle } from './api';\nexport function use() { handle(); }\n",
            ),
            (
                "src/listeners.ts",
                "import { handle } from './api';\nexport const listeners = [handle];\n",
            ),
        ],
        false,
    );
    std::fs::remove_file(root.path().join("tsconfig.json")).expect("use the language server's inferred project");
    let reply = outcome(
        root.path(),
        "refs",
        "src/api.ts#serve",
        &["--usage", "call"],
        0,
    );
    assert_eq!(
        references(&reply["value"]),
        BTreeSet::from(["src/use.ts:2:25".to_owned()])
    );
    let all = outcome(root.path(), "refs", "src/api.ts#serve", &[], 0);
    assert!(
        references(&all["value"]).contains("src/listeners.ts:2:27"),
        "{all}"
    );
}

#[test]
fn a_property_that_a_binding_takes_out_of_an_object_is_followed_to_its_local_name() {
    let root = workspace(
        &[
            (
                "src/options.ts",
                "export interface Options {\n  spreadTop: number;\n}\nexport function read(options: Options): number {\n  const {\n    spreadTop: renamed,\n  } = options;\n  return renamed;\n}\n",
            ),
            (
                "src/depth.ts",
                "export interface Options {\n  depth: number;\n}\nexport interface Unrelated {\n  depth: number;\n}\nexport function read(other: Unrelated): number {\n  const { depth } = other;\n  return depth;\n}\n",
            ),
        ],
        true,
    );
    // The pattern is on three lines. The first build read one line and called the name
    // ambiguous.
    let answer = outcome(
        root.path(),
        "refs",
        "src/options.ts#Options.spreadTop",
        &[],
        0,
    );
    assert_eq!(answer["kind"], "answered");
    assert_eq!(
        references(&answer["value"]),
        BTreeSet::from([
            "src/options.ts:6:5".to_owned(),
            "src/options.ts:6:16".to_owned(),
            "src/options.ts:8:10".to_owned(),
        ])
    );
    assert_eq!(
        aliases(&answer["value"]),
        BTreeMap::from([
            ("src/options.ts:6:16".to_owned(), "renamed".to_owned()),
            ("src/options.ts:8:10".to_owned(), "renamed".to_owned()),
        ])
    );

    // A property with the same name on another object is no use of the target, and neither is
    // the local name that takes it.
    let target = "src/depth.ts#Options.depth";
    let answer = outcome(root.path(), "can-delete", target, &[], 0);
    assert_eq!(answer["kind"], "answered");
    assert_eq!(references(&answer["value"]), BTreeSet::new());
    assert_eq!(
        others(&answer["value"]),
        BTreeMap::from([
            ("src/depth.ts:2:3".to_owned(), "declaration".to_owned()),
            ("src/depth.ts:5:3".to_owned(), "other_symbol".to_owned()),
            ("src/depth.ts:8:11".to_owned(), "other_symbol".to_owned()),
            ("src/depth.ts:9:10".to_owned(), "other_symbol".to_owned()),
        ])
    );
}

#[test]
fn a_method_that_implements_an_interface_member_is_tied_to_it_and_is_no_reference() {
    let root = workspace(
        &[(
            "src/shape.ts",
            "export interface Shape {\n  area(): number;\n}\nexport class Square implements Shape {\n  area(): number {\n    return 1;\n  }\n}\n",
        )],
        true,
    );
    // Nothing calls `area`. The language server lists each of the two declarations among the
    // references to the other one.
    let cases: Vec<(String, String, String)> =
        serde_json::from_str(include_str!("../../fixtures/related-members.json")).unwrap();
    for (target, own, tied) in cases {
        let target = target.as_str();
        // A yes for `Square.area` would be wrong: without it the class does not implement
        // the interface.
        let answer = cannot_delete(root.path(), target);
        assert_eq!(references(&answer["value"]), BTreeSet::new(), "{target}");
        assert_eq!(
            others(&answer["value"]),
            BTreeMap::from([
                (own, "declaration".to_owned()),
                (tied, "related_declaration".to_owned()),
            ]),
            "{target}"
        );
    }
    let in_text = code(root.path(), &["can-delete", "src/shape.ts#Shape.area"]);
    assert_eq!(in_text.status.code(), Some(1));
    assert_eq!(
        stdout(&in_text).lines().next(),
        Some("no: no reference to Shape.area, and 1 implementation and 1 related declaration tied to it")
    );
}

#[test]
fn merged_type_and_value_follow_both_native_lists_without_counting_a_shared_import_twice() {
    let root = workspace(
        &[
            (
                "src/model.ts",
                "export const Item = { id: 1 };\nexport type Item = typeof Item;\n",
            ),
            (
                "src/use.ts",
                "import { Item as Row } from './model';\nconst row: Row = Row;\n",
            ),
            (
                "src/other.ts",
                "export type Item = number;\nexport const other: Item = 3;\n",
            ),
        ],
        true,
    );
    let answer = outcome(
        root.path(),
        "refs",
        "src/model.ts#Item",
        &["--line", "2"],
        0,
    );
    assert_eq!(answer["kind"], "answered");
    assert_eq!(list(&answer["value"]["symbol"]["declarations"]).len(), 2);
    assert_eq!(
        references(&answer["value"]),
        BTreeSet::from([
            "src/model.ts:2:27".to_owned(),
            "src/use.ts:1:10".to_owned(),
            "src/use.ts:1:18".to_owned(),
            "src/use.ts:2:12".to_owned(),
            "src/use.ts:2:18".to_owned(),
        ])
    );
}

const SIGNAL: &str = "src/api.js#signal";
const TYPES: &str = "export declare function signal(): void;\n";

#[test]
fn an_unmapped_workspace_declaration_cannot_rule_out_a_typescript_caller() {
    let root = workspace(
        &[
            (".gitignore", "built/\n"),
            ("src/api.ts", "export function signal() {}\n"),
            ("built/api.d.ts", TYPES),
            ("node_modules/foreign/index.d.ts", TYPES),
            (
                "src/client.ts",
                "import { signal as emit } from '../built/api';\nemit();\n",
            ),
            (
                "src/other.ts",
                "import { signal } from 'foreign';\nsignal();\n",
            ),
        ],
        false,
    );
    let reply = outcome(
        root.path(),
        "refs",
        "src/api.ts#signal",
        &["--usage", "call", "--expect", "none"],
        2,
    );
    let gaps = list(&reply["coverage"]["gaps"]);
    assert_eq!(gaps.len(), 1, "{reply}");
    assert_eq!(gaps[0]["file"], "src/client.ts");
    assert!(text(&gaps[0]["reason"]).contains("declarationMap"));
    assert!(references(&reply["value"]).is_empty());
}

fn javascript_project(files: &[(&str, &str)]) -> TempDir {
    let root = workspace(files, false);
    std::fs::write(
        root.path().join("src/api.js"),
        "export function signal() {}\n",
    )
    .expect("write the JavaScript implementation");
    std::fs::write(root.path().join("tsconfig.json"), r#"{"compilerOptions":{"allowJs":true,"checkJs":true,"module":"esnext","moduleResolution":"bundler","noEmit":true},"include":["src"]}"#).expect("write the JavaScript compiler options");
    root
}

#[test]
fn source_definitions_recover_runtime_calls_without_conflating_declarations() {
    let root = javascript_project(&[
        ("src/api.d.ts", TYPES),
        ("src/other.js", "export function signal() {}\n"),
        ("src/browser.js", "export const signal = () => {};\n"),
        (
            "src/choose.js",
            "import * as api from './api.js';\nimport * as browser from './browser.js';\nconst { signal } = Math.random() ? api : browser;\nsignal();\n",
        ),
        (
            "src/only-browser.js",
            "import * as browser from './browser.js';\nconst { signal } = browser;\nsignal();\n",
        ),
        ("src/other.d.ts", TYPES),
        (
            "src/consumer.js",
            "import { signal as emit } from './api.js';\nemit();\nfunction shadow(emit) { emit(); }\n",
        ),
        (
            "src/unrelated.js",
            "import { signal } from './other.js';\nsignal();\n",
        ),
    ]);
    let calls = outcome(root.path(), "refs", SIGNAL, &["--usage", "call"], 0);
    assert_eq!(
        references(&calls["value"]),
        BTreeSet::from([
            "src/consumer.js:2:1".to_owned(),
            "src/choose.js:4:1".to_owned()
        ])
    );
    let args = ["reach", "--symbol", SIGNAL, "--depth", "direct", "--json"];
    let direct = code(root.path(), &args);
    let reply: Value = serde_json::from_slice(&direct.stdout).expect("direct reach returned JSON");
    assert_eq!(direct.status.code(), Some(0), "{reply}");
    let files = list(&reply["value"]["reached"]);
    let paths = files
        .iter()
        .map(|v| text(&v["via"]["at"]["file"]))
        .collect::<BTreeSet<_>>();
    assert_eq!(
        paths,
        BTreeSet::from(["src/choose.js", "src/consumer.js"]),
        "{reply}"
    );
}

#[test]
fn a_missing_runtime_behind_an_alias_cannot_prove_no_calls() {
    let root = javascript_project(&[
        ("src/public.d.ts", TYPES),
        (
            "src/call.js",
            "import { signal as emit } from './public.js';\nemit();\n",
        ),
    ]);
    let reply = outcome(
        root.path(),
        "refs",
        SIGNAL,
        &["--usage", "call", "--expect", "none"],
        2,
    );
    assert_eq!(reply["kind"], "incomplete");
    assert!(references(&reply["value"]).is_empty());
    assert!(
        list(&reply["coverage"]["gaps"])
            .iter()
            .any(|gap| gap["file"] == "src/call.js")
    );
}

#[test]
fn a_reassigned_member_is_uncertain_without_losing_immutable_aliases() {
    let root = workspace(
        &[
            (
                "src/origin.ts",
                "export function send() {}\nfunction other() {}\nconst first = send;\nexport const second = first;\nexport const stable = { run: second };\nexport const replaced = { run: send };\nreplaced.run = other;\nexport const overwritten = { run: send, run: other };\n",
            ),
            (
                "src/ui.ts",
                "import { stable, replaced, overwritten, second as dispatch } from './origin';\nexport function ui() {\n  stable.run();\n  dispatch();\n  replaced.run();\n  overwritten.run();\n}\n",
            ),
        ],
        false,
    );
    let reply = outcome(
        root.path(),
        "refs",
        "src/origin.ts#send",
        &["--usage", "call"],
        2,
    );
    assert_eq!(
        references(&reply["value"]),
        BTreeSet::from(["src/ui.ts:3:10".to_owned(), "src/ui.ts:4:3".to_owned()]),
        "{reply}"
    );
    let gaps = list(&reply["coverage"]["gaps"]);
    assert_eq!(gaps.len(), 1, "{reply}");
    assert_eq!(gaps[0]["file"], "src/ui.ts");
    assert_eq!(gaps[0]["at"][0]["line"], 5);
}
