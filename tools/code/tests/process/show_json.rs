//! One `show` of a file, read as the JSON of its answer. The process tests of the outline share it.

use std::path::Path;
use std::process::{Command, Output};

use serde_json::{Value, json};

use crate::asking::{binary, list, path_with_tsrs, text};
use crate::keys::workspace;

#[test]
#[ignore = "requires the pinned vscode-langservers-extracted bundle in CODE_BELT_JSON_SERVER_DIR"]
fn a_package_manifest_lists_its_typescript_entry_targets() {
    let root = workspace(
        &[(
            "packages/sample/package.json",
            r#"{"exports":{".":{"types":"./src/index.d.ts","import":"./src/index.js"},"./extra":"./src/extra.ts"}}"#,
        )],
        false,
    );
    let answer = show_json(root.path(), "packages/sample/package.json");
    assert_eq!(answer["kind"], "answered", "{answer}");
    assert_eq!(
        answer["value"]["outline"]["packageEntryPoints"],
        json!({
            ".":["./src/index.d.ts", "./src/index.js"],
            "./extra":["./src/extra.ts"]
        }),
        "{answer}"
    );
}

pub(crate) fn show_json(root: &Path, file: &str) -> Value {
    let output = crate::asking::command()
        .arg("show")
        .arg("--workspace")
        .arg(root)
        .arg(file)
        .arg("--json")
        .output()
        .expect("run Code Belt");
    serde_json::from_slice(&output.stdout).expect("Code Belt returns one outcome")
}

#[test]
fn a_missing_json_server_makes_show_unavailable_with_its_install_command() {
    let root = workspace(&[("sample.json", r#"{"total":1}"#)], false);
    let output = Command::new(binary())
        .arg("show")
        .arg("--workspace")
        .arg(root.path())
        .arg("sample.json")
        .arg("--json")
        .env_remove("CODE_BELT_JSON_SERVER_DIR")
        .output()
        .expect("run Code Belt");
    let answer: Value = serde_json::from_slice(&output.stdout).expect("Code Belt returns one outcome");
    assert_eq!(answer["kind"], "unavailable", "{answer}");
    assert_eq!(
        answer["missing"]["getItWith"],
        "Install the Code Belt Node runtime from the binary release directory with `./code-belt-setup code-node`, or from the Code Belt source root with `cargo run --locked -p ait-release --example code-belt-setup -- code-node`, then npm install --prefix \"$HOME/.cache/code-belt/json\" --ignore-scripts --omit=dev --bin-links=false --save-exact vscode-langservers-extracted@4.10.0, then set CODE_BELT_JSON_SERVER_DIR to that absolute directory",
        "{answer}"
    );
}

#[test]
fn an_index_cache_inside_the_workspace_is_refused_even_through_a_link() {
    let root = workspace(&[("src/main.ts", "export const value = 1;")], false);
    let environment = tempfile::tempdir().expect("a cache location outside the workspace");
    let link = environment.path().join("workspace");
    std::os::unix::fs::symlink(root.path(), &link).expect("a link into the workspace");
    for (configured, actual) in [
        (root.path().join("cache"), root.path().join("cache")),
        (link.join("nested"), root.path().join("nested")),
    ] {
        let output = with_cache(root.path(), &configured, &["show", "src"]);
        assert_eq!(output.status.code(), Some(2), "{output:?}");
        let outcome: Value = serde_json::from_slice(&output.stdout).expect("an outcome");
        assert_eq!(outcome["coverage"]["gaps"][0]["source"], "index");
        assert_eq!(outcome["value"]["entries"][0]["freshness"]["kind"], "live");
        assert!(!actual.exists(), "{actual:?}");
    }
    let outside = environment.path().join("cache");
    let control = with_cache(root.path(), &outside, &["show", "src"]);
    assert_eq!(control.status.code(), Some(0), "{control:?}");
    assert!(outside.join("code-belt/index").is_dir());
}

#[test]
fn a_live_reference_answer_fills_the_index_and_new_inputs_make_it_stale() {
    let root = workspace(
        &[
            ("src/library.ts", "export function greet() { return 1; }\n"),
            (
                "src/main.ts",
                "import { greet } from './library';\ngreet();\n",
            ),
        ],
        false,
    );
    let cache = tempfile::tempdir().expect("a cache outside the workspace");
    let show = || cached_answer(root.path(), cache.path(), &["show", "src/library.ts"]);
    let first = show();
    assert_eq!(
        first["value"]["meaning"][0]["meaning"]["freshness"]["kind"],
        "pending"
    );

    let target = "src/library.ts#greet";
    let live = cached_answer(root.path(), cache.path(), &["refs", target]);
    assert_eq!(live["kind"], "answered");
    let answer = show();
    let meaning = fresh_meaning(&answer);
    assert_eq!(meaning["origin"]["program"]["name"], "tsrs");
    assert_eq!(
        reference_lines(meaning),
        [("src/main.ts", 1), ("src/main.ts", 2)]
    );
    let folder = || cached_answer(root.path(), cache.path(), &["show", "src"]);
    assert_eq!(folder_declaration_meaning(&folder()), meaning);
    assert_small_folder_budget(root.path(), cache.path());
    let search = || cached_answer(root.path(), cache.path(), &["find", "greet"]);
    assert_eq!(search()["value"]["found"][0]["meaning"], *meaning);

    std::fs::write(
        root.path().join("src/extra.ts"),
        "import { greet } from './library';\nexport const value = greet();\n",
    )
    .expect("a new source that can add a reference");
    let answer = show();
    let freshness = &answer["value"]["meaning"][0]["meaning"]["freshness"];
    assert_eq!(freshness["kind"], "stale", "{answer}");
    assert_eq!(freshness["changed"], json!(["src/extra.ts"]));
    assert_eq!(
        folder_declaration_meaning(&folder())["freshness"],
        *freshness
    );
    assert_eq!(
        search()["value"]["found"][0]["meaning"]["freshness"],
        *freshness
    );

    assert_refreshed_meaning(root.path(), cache.path(), target);
}

fn assert_refreshed_meaning(root: &Path, cache: &Path, target: &str) {
    let refreshed = cached_answer(root, cache, &["refs", target]);
    assert_eq!(refreshed["kind"], "answered");
    let answer = cached_answer(root, cache, &["show", "src/library.ts"]);
    let meaning = fresh_meaning(&answer);
    assert_eq!(
        reference_lines(meaning),
        [
            ("src/extra.ts", 1),
            ("src/extra.ts", 2),
            ("src/main.ts", 1),
            ("src/main.ts", 2)
        ]
    );
}

fn reference_lines(meaning: &Value) -> Vec<(&str, u64)> {
    list(&meaning["references"])
        .iter()
        .map(|reference| {
            let span = &reference["span"];
            (
                text(&span["file"]),
                span["start"]["line"].as_u64().expect("a line"),
            )
        })
        .collect()
}

fn folder_declaration_meaning(answer: &Value) -> &Value {
    let library = list(&answer["value"]["entries"])
        .iter()
        .find(|item| item["file"] == "src/library.ts")
        .expect("library outline in the folder");
    &library["meaning"][0]["meaning"]
}

fn assert_small_folder_budget(root: &Path, cache: &Path) {
    let page = cached_answer(root, cache, &["show", "src", "--budget", "1"]);
    let entries = list(&page["value"]["entries"]);
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0]["file"], "src/library.ts");
    assert!(entries[0]["meaning"].is_null());
    assert_eq!(
        entries[0]["next"]["request"]["target"],
        json!({"kind":"file","file":"src/library.ts"})
    );
    assert_eq!(
        page["value"]["next"]["request"]["afterFile"],
        "src/library.ts"
    );
}

fn fresh_meaning(answer: &Value) -> &Value {
    let meaning = &answer["value"]["meaning"][0]["meaning"];
    assert_eq!(meaning["freshness"]["kind"], "fresh", "{answer}");
    meaning
}

fn cached_answer(root: &Path, cache: &Path, words: &[&str]) -> Value {
    let output = with_cache(root, cache, words);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    serde_json::from_slice(&output.stdout).expect("a Code Belt answer")
}

fn with_cache(root: &Path, cache: &Path, words: &[&str]) -> Output {
    crate::asking::command()
        .args(words)
        .arg("--json")
        .current_dir(root)
        .env("PATH", path_with_tsrs())
        .env("XDG_CACHE_HOME", cache)
        .output()
        .expect("run Code Belt with a cache location")
}
