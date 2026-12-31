//! File and anchor deletion judgments through the real CLI.

use serde_json::json;

use crate::asking::{code, list};
use crate::graph::answer;
use crate::keys::workspace;
use crate::pinned::pinned_fallow;

#[test]
fn a_module_consumer_prevents_file_deletion() {
    let root = workspace(
        &[
            ("src/storage.ts", "export const state = 1;"),
            (
                "src/consumer.ts",
                "import { state } from './storage'; console.log(state);",
            ),
        ],
        false,
    );
    let found = answer(root.path(), &["can-delete", "src/storage.ts", "--json"], 1);
    let edges = list(&found["value"]["moduleEdges"]);
    assert_eq!(edges.len(), 1);
    assert_eq!(edges[0]["from"]["file"], "src/consumer.ts");
    assert_eq!(edges[0]["to"], "src/storage.ts");
    let text = code(root.path(), &["can-delete", "src/storage.ts"]);
    assert_eq!(text.status.code(), Some(1), "{text:?}");
    assert!(String::from_utf8_lossy(&text.stdout).starts_with("no:"));
}

#[test]
fn no_observed_consumer_is_incomplete_without_the_required_fallow_report() {
    let root = private_project(&[("src/storage.ts", "export const state = 1;")]);
    let programs = tempfile::tempdir().expect("an empty program store");
    let output = crate::asking::command()
        .args(["can-delete", "src/storage.ts", "--json"])
        .current_dir(root.path())
        .env("XDG_DATA_HOME", programs.path())
        .output()
        .expect("run without the pinned convention source");
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    let found: serde_json::Value = serde_json::from_slice(&output.stdout).expect("the outcome");
    assert_eq!(
        found["coverage"]["gaps"][0]["kind"],
        "evidence_source_unavailable"
    );
    assert_eq!(found["coverage"]["gaps"][0]["program"], pinned_fallow());
}

fn private_project(files: &[(&str, &str)]) -> tempfile::TempDir {
    let mut contents = vec![
        (
            "package.json",
            r#"{"name":"deletion-proof","private":true,"main":"src/main.ts"}"#,
        ),
        ("src/main.ts", "export const main = true;"),
    ];
    contents.extend_from_slice(files);
    workspace(&contents, false)
}

#[test]
fn a_document_link_can_keep_a_source_file_without_a_module_consumer() {
    let root = private_project(&[
        ("src/storage.ts", "export const state = 1;"),
        ("docs/guide.md", "[storage](../src/storage.ts)\n"),
    ]);
    let found = answer(root.path(), &["can-delete", "src/storage.ts", "--json"], 1);
    assert_eq!(found["value"]["moduleEdges"], json!([]));
    let links = list(&found["value"]["formatReferences"]);
    assert_eq!(links.len(), 1);
    assert_eq!(links[0]["from"]["file"], "docs/guide.md");
    assert_eq!(links[0]["to"]["file"], "src/storage.ts");
}

#[test]
fn a_file_is_clear_when_the_graph_and_fallow_find_no_dependency() {
    let root = private_project(&[("src/storage.ts", "export const state = 1;")]);
    let found = answer(root.path(), &["can-delete", "src/storage.ts", "--json"], 0);
    assert_eq!(found["value"]["moduleEdges"], json!([]));
    assert_eq!(found["value"]["formatReferences"], json!([]));
    let entry = answer(root.path(), &["can-delete", "src/main.ts", "--json"], 2);
    assert_eq!(entry["coverage"]["gaps"][0]["kind"], "sources_disagree");
}

#[test]
fn a_document_anchor_is_only_clear_when_the_link_catalog_has_no_reference() {
    let root = workspace(
        &[
            ("guide.md", "# Keep\n\n# Clear\n"),
            ("readme.md", "[read](guide.md#keep)\n"),
        ],
        false,
    );
    let used = answer(root.path(), &["can-delete", "guide.md#keep", "--json"], 1);
    let edges = list(&used["value"]["formatReferences"]);
    assert_eq!(edges.len(), 1);
    assert_eq!(edges[0]["from"]["file"], "readme.md");
    let clear = answer(root.path(), &["can-delete", "guide.md#clear", "--json"], 0);
    assert_eq!(clear["value"]["formatReferences"], json!([]));
    assert!(list(&clear["value"]["limits"]).contains(&json!("name_built_from_strings")));
}

#[test]
fn a_root_relative_link_with_no_admitted_site_root_blocks_a_deletion_verdict() {
    let root = workspace(
        &[
            ("guide.md", "# Keep\n"),
            ("index.html", "<a href=\"/guide.md#keep\">Guide</a>\n"),
        ],
        false,
    );
    for target in ["guide.md", "guide.md#keep"] {
        let found = answer(root.path(), &["can-delete", target, "--json"], 2);
        assert_eq!(found["value"]["formatReferences"], json!([]));
        let gaps = list(&found["coverage"]["gaps"]);
        assert_eq!(gaps.len(), 1, "{target}: {found}");
        assert_eq!(gaps[0]["file"], "index.html");
        assert_eq!(gaps[0]["kind"], "no_verdict");
        assert_eq!(gaps[0]["at"], json!([{"line":1,"column":10}]));
    }
}

#[test]
fn links_through_aliases_keep_the_same_physical_file_and_anchor() {
    let root = private_project(&[
        ("src/storage.ts", "export const state = 1;"),
        ("docs/guide.md", "# Keep\n"),
        (
            "readme.md",
            "[source](src/alias.ts) and [heading](alias/guide.md#keep)\n",
        ),
    ]);
    std::os::unix::fs::symlink("storage.ts", root.path().join("src/alias.ts")).expect("a source alias");
    std::os::unix::fs::symlink("docs", root.path().join("alias")).expect("a folder alias");
    for target in ["src/storage.ts", "docs/guide.md#keep"] {
        let found = answer(root.path(), &["can-delete", target, "--json"], 1);
        let references = list(&found["value"]["formatReferences"]);
        assert_eq!(references.len(), 1, "{target}: {found}");
        assert_eq!(references[0]["from"]["file"], "readme.md");
    }
}

#[test]
fn an_unplaced_link_holds_a_deletion_only_when_it_could_spell_the_file() {
    let root = private_project(&[
        ("src/storage.ts", "export const state = 1;"),
        ("docs/guide.md", "[defaults](/charts/files/default.yaml)\n"),
    ]);
    let found = answer(root.path(), &["can-delete", "src/storage.ts", "--json"], 0);
    assert_eq!(found["value"]["formatReferences"], json!([]));
    let spelled = private_project(&[
        ("src/storage.ts", "export const state = 1;"),
        ("docs/guide.md", "[storage](/src/storage.ts)\n"),
    ]);
    let held = answer(
        spelled.path(),
        &["can-delete", "src/storage.ts", "--json"],
        2,
    );
    let reason = held["coverage"]["gaps"][0]["reason"]
        .as_str()
        .unwrap_or_default();
    assert!(reason.contains("no admitted path"), "{held}");
}

#[test]
fn an_unparsed_document_holds_a_deletion_only_when_it_could_spell_the_file() {
    // The quotes of a Hugo call inside an attribute end the attribute, so the HTML does not parse.
    let template = "<html><head><link rel=\"stylesheet\" href=\"{{ relURL \"css/site.css\" }}\"></head></html>\n";
    let root = private_project(&[
        ("src/storage.ts", "export const state = 1;"),
        ("layouts/base.html", template),
    ]);
    answer(root.path(), &["can-delete", "src/storage.ts", "--json"], 0);
    let spelling = format!("{template}<!-- storage -->\n");
    let spelled = private_project(&[
        ("src/storage.ts", "export const state = 1;"),
        ("layouts/base.html", &spelling),
    ]);
    let held = answer(
        spelled.path(),
        &["can-delete", "src/storage.ts", "--json"],
        2,
    );
    assert!(held.to_string().contains("layouts/base.html"), "{held}");
}

#[test]
fn an_unread_file_holds_a_deletion_only_when_it_could_spell_the_file() {
    let silent = private_project(&[
        ("src/storage.ts", "export const state = 1;"),
        ("scripts/seed.sh", "#!/bin/sh\necho seeding\n"),
    ]);
    let found = answer(
        silent.path(),
        &["can-delete", "src/storage.ts", "--json"],
        0,
    );
    assert_eq!(
        found["coverage"]["gaps"],
        serde_json::Value::Null,
        "{found}"
    );

    let spelled = private_project(&[
        ("src/storage.ts", "export const state = 1;"),
        ("scripts/seed.sh", "#!/bin/sh\nnode src/storage.ts\n"),
    ]);
    let found = answer(
        spelled.path(),
        &["can-delete", "src/storage.ts", "--json"],
        2,
    );
    let gaps = list(&found["coverage"]["gaps"]);
    assert_eq!(gaps.len(), 1, "{found}");
    assert_eq!(gaps[0]["kind"], "unread_language");
    assert_eq!(gaps[0]["file"], "scripts/seed.sh");
}

#[test]
fn an_unread_file_holds_an_index_file_only_when_it_could_spell_its_folder() {
    let root = private_project(&[
        ("src/storage/index.ts", "export const state = 1;"),
        ("views/page.ejs", "<p><%= index %></p>\n"),
        ("scripts/seed.sh", "#!/bin/sh\nnode src/storage\n"),
    ]);
    let found = answer(
        root.path(),
        &["can-delete", "src/storage/index.ts", "--json"],
        2,
    );
    let gaps = list(&found["coverage"]["gaps"]);
    assert_eq!(gaps.len(), 1, "{found}");
    assert_eq!(gaps[0]["file"], "scripts/seed.sh");
}
