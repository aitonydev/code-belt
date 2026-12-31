use serde_json::{Value, json};

use crate::asking::{code, list, text};
use crate::show_json::show_json;

#[test]
fn a_missing_anchor_is_a_typed_fact_and_repair_changes_the_snapshot() {
    let root = tempfile::tempdir().expect("a document workspace");
    std::fs::write(root.path().join("doc.md"), "[setup](guide.md#setup)\n").expect("the link");
    let guide = root.path().join("guide.md");
    std::fs::write(&guide, "# Introduction\n").expect("a complete document without the anchor");
    let missing = crate::graph::answer(root.path(), &["uses", "doc.md", "--json"], 2);
    assert_eq!(missing["kind"], "incomplete", "{missing}");
    assert_eq!(missing["coverage"]["population"], 2);
    let facts = list(&missing["coverage"]["gaps"]);
    assert_eq!(facts.len(), 1);
    assert_eq!(
        facts[0]["missingTarget"],
        json!({"kind":"anchor","file":"guide.md","anchor":"setup"})
    );
    assert_eq!(facts[0]["at"], json!([{"line":1,"column":9}]));
    assert_eq!(
        facts[0]["reason"],
        "the anchor is missing from the document"
    );
    assert_eq!(missing["value"]["formatReferences"], json!([]));

    std::fs::write(&guide, "# Setup\n").expect("repair the anchor");
    let repaired = crate::graph::answer(root.path(), &["uses", "doc.md", "--json"], 0);
    assert!(repaired["coverage"].get("gaps").is_none(), "{repaired}");
    assert_eq!(
        repaired["value"]["formatReferences"][0]["to"],
        json!({"kind":"anchor","file":"guide.md","anchor":"setup"})
    );
    assert_ne!(missing["value"]["snapshot"], repaired["value"]["snapshot"]);
}

#[test]
fn a_missing_linked_file_is_typed_and_creation_changes_the_snapshot() {
    let root = tempfile::tempdir().expect("a document workspace");
    std::fs::write(root.path().join("doc.md"), "[guide](nested/guide.md)\n").expect("the link");
    let missing = crate::graph::answer(root.path(), &["uses", "doc.md", "--json"], 2);
    assert_eq!(
        missing["coverage"]["gaps"][0]["missingTarget"],
        json!({"kind":"file","file":"nested/guide.md"})
    );
    std::fs::create_dir(root.path().join("nested")).expect("guide folder");
    std::fs::write(root.path().join("nested/guide.md"), "# Guide\n").expect("the guide");
    let repaired = crate::graph::answer(root.path(), &["uses", "doc.md", "--json"], 0);
    assert_eq!(
        repaired["value"]["formatReferences"][0]["to"],
        json!({"kind":"file","file":"nested/guide.md"})
    );
    assert_ne!(missing["value"]["snapshot"], repaired["value"]["snapshot"]);
}

#[test]
fn ambiguous_anchors_and_unreadable_links_do_not_claim_absence() {
    let root = tempfile::tempdir().expect("a document workspace");
    let outside = tempfile::tempdir().expect("outside the workspace");
    std::fs::write(
        root.path().join("doc.md"),
        "[a](duplicate.html#repeat) [b](broken.md) [c](escape/missing.md)\n",
    )
    .expect("the links");
    std::fs::write(
        root.path().join("duplicate.html"),
        "<b id=\"repeat\"></b><i id=\"repeat\"></i>",
    )
    .expect("duplicate anchors");
    std::os::unix::fs::symlink("absent.md", root.path().join("broken.md")).expect("a dangling link");
    std::os::unix::fs::symlink(outside.path(), root.path().join("escape")).expect("outside folder link");
    let reply = crate::graph::answer(root.path(), &["uses", "doc.md", "--json"], 2);
    let gaps = list(&reply["coverage"]["gaps"]);
    assert_eq!(
        gaps.len(),
        3,
        "one ambiguous anchor and two unreadable paths: {reply}"
    );
    assert!(
        gaps.iter().all(|gap| gap.get("missingTarget").is_none()),
        "{reply}"
    );
    assert_eq!(reply["value"]["formatReferences"], json!([]));
}

#[test]
fn selecting_a_removed_anchor_returns_the_typed_missing_target() {
    let root = tempfile::tempdir().expect("a document workspace");
    std::fs::write(root.path().join("guide.md"), "# Introduction\n").expect("the guide");
    let reply = crate::graph::answer(root.path(), &["refs", "guide.md#setup", "--json"], 3);
    assert_eq!(
        reply,
        json!({"kind":"refused","refusal":{"kind":"format_target_missing","target":{"kind":"anchor","file":"guide.md","anchor":"setup"}}})
    );
}

#[test]
fn mcp_and_rpc_keep_missing_targets_and_uncertain_gaps_distinct() {
    let root = tempfile::tempdir().expect("a document workspace");
    std::fs::write(
        root.path().join("index.html"),
        "<a href=\"guide.html#gone\">gone</a><a href=\"guide.html#repeat\">repeat</a>",
    )
    .expect("links");
    std::fs::write(
        root.path().join("guide.html"),
        "<b id=\"repeat\"></b><i id=\"repeat\"></i>",
    )
    .expect("anchors");
    let mut server = super::serve::support::Server::start(root.path(), &[]);
    let arguments = json!({"target":{"kind":"file","file":"index.html"}});
    let rpc = server.ask("uses", &arguments);
    let mcp = server.ask("tools/call", &json!({"name":"uses","arguments":arguments}));
    let expected = crate::graph::answer(root.path(), &["uses", "index.html", "--json"], 2);
    assert_eq!(rpc["result"], expected);
    assert_eq!(mcp["result"]["structuredContent"], expected);
    let gaps = list(&expected["coverage"]["gaps"]);
    assert_eq!(gaps.len(), 2);
    assert_eq!(
        gaps[0]["missingTarget"],
        json!({"kind":"anchor","file":"guide.html","anchor":"gone"})
    );
    assert!(gaps[1].get("missingTarget").is_none());
    assert_eq!(
        gaps[1]["reason"],
        "the anchor has multiple declarations in the document"
    );
}

#[test]
fn an_index_without_a_name_makes_the_outline_incomplete_and_names_the_gap() {
    let root = tempfile::tempdir().expect("format workspace");
    std::fs::write(
        root.path().join("unnamed.sql"),
        "-- dialect: postgresql\nCREATE TABLE people (id int);\nCREATE INDEX ON people (id);\n",
    )
    .expect("write the SQL file");
    let reply = show_json(root.path(), "unnamed.sql");
    assert_eq!(reply["kind"], "incomplete", "{reply}");
    let gaps = reply["coverage"]["gaps"]
        .as_array()
        .expect("the gaps of an incomplete answer");
    let reasons: Vec<&str> = gaps
        .iter()
        .filter_map(|gap| gap["reason"].as_str())
        .collect();
    assert_eq!(reasons, ["an index without a name is not read"], "{reply}");
    assert_eq!(text(&reply["value"]["outline"]["file"]), "unnamed.sql");
}

#[test]
fn embedded_css_import_names_the_local_stylesheet_in_outer_coordinates() {
    let root = tempfile::tempdir().expect("format workspace");
    std::fs::create_dir(root.path().join("assets")).expect("stylesheet directory");
    let html = "<main>é<style>@import \"assets/site.css\";</style></main>\n";
    std::fs::write(root.path().join("page.html"), html).expect("HTML source");
    std::fs::write(root.path().join("assets/site.css"), "body {}\n").expect("CSS source");

    for args in [
        ["uses", "page.html", "--json"],
        ["refs", "assets/site.css", "--json"],
    ] {
        let reply = crate::graph::answer(root.path(), &args, 0);
        assert_eq!(
            reply["value"]["formatReferences"],
            json!([{
                "from": {"file":"page.html","start":{"line":1,"column":24},"end":{"line":1,"column":39}},
                "to": {"kind":"file","file":"assets/site.css"},
                "origin": {"source":"syntax","program":{"name":"tree-sitter-css","version":"0.25.0"}}
            }]),
            "{args:?}",
        );
    }
}

#[test]
fn templated_html_base_withholds_embedded_document_links() {
    let root = tempfile::tempdir().expect("format workspace");
    let html = "<head><base href=\"{{dir}}/\"><style>@import \"site.css\";</style></head>\n";
    let page = root.path().join("page.html");
    let css = root.path().join("site.css");
    std::fs::write(&page, html).expect("HTML source");
    std::fs::write(&css, "body {}\n").expect("decoy stylesheet");

    for args in [
        ["uses", "page.html", "--json"],
        ["refs", "site.css", "--json"],
    ] {
        let reply = crate::graph::answer(root.path(), &args, 2);
        assert_eq!(reply["kind"], "incomplete", "{reply}");
        assert_eq!(reply["value"]["formatReferences"], json!([]));
        assert_eq!(
            reply["coverage"]["gaps"],
            json!([{
                "kind":"no_verdict","file":"page.html","at":[{"line":1,"column":13}],
                "reason":"an HTML base href is not qualified for local link resolution"
            }]),
        );
    }
    assert_eq!(std::fs::read_to_string(page).expect("HTML source"), html);
    assert_eq!(
        std::fs::read_to_string(css).expect("CSS source"),
        "body {}\n"
    );
}

#[test]
#[ignore = "requires the pinned vscode-langservers-extracted bundle in CODE_BELT_JSON_SERVER_DIR"]
fn json_duplicate_decoded_keys_are_incomplete_with_the_repeat_position() {
    let root = tempfile::tempdir().expect("format workspace");
    let path = root.path().join("settings.json");
    let valid = r#"{"first":{"a.b":1},"second":{"a\u002eb":2}}"#;
    std::fs::write(&path, valid).expect("JSON source");
    let reply = show_json(root.path(), "settings.json");
    assert_eq!(reply["kind"], "answered", "{reply}");

    let duplicate = r#"{"first":{"a.b":1,"a\u002eb":2}}"#;
    std::fs::write(&path, duplicate).expect("JSON source");
    let reply = show_json(root.path(), "settings.json");
    assert_eq!(reply["kind"], "incomplete", "{reply}");
    assert_eq!(
        reply["coverage"]["gaps"],
        json!([{
            "kind":"no_verdict","file":"settings.json","at":[{"line":1,"column":19}],
            "reason":"a JSON object repeats this key"
        }]),
    );
    let output = code(root.path(), &["find", "first.a%2Eb", "--json"]);
    let found: Value = serde_json::from_slice(&output.stdout).expect("outcome");
    assert_eq!(output.status.code(), Some(2), "{found}");
    assert_eq!(found["coverage"]["gaps"], reply["coverage"]["gaps"]);
    let declarations = list(&found["value"]["found"]);
    assert_eq!(declarations.len(), 2, "{found}");
    for (declaration, column) in declarations.iter().zip([11, 19]) {
        assert_eq!(declaration["name"], json!(["first", "a%2Eb"]));
        assert_eq!(
            declaration["declaration"]["span"]["start"]["column"],
            column
        );
    }
}

#[test]
fn markdown_names_broken_links_and_keeps_a_legacy_html_anchor() {
    let root = tempfile::tempdir().expect("format workspace");
    std::fs::write(
        root.path().join("doc.md"),
        concat!(
            "# Guide\n\n",
            "[full][missing] and [plain]\n\n",
            "<div>\n",
            "<a href=\"page.html#old\">old</a>\n",
            "<a href=\"page.html#legacy\">legacy</a>\n",
            "<a href=\"page.html#absent\">broken</a>\n",
            "</div>\n",
        ),
    )
    .expect("Markdown");
    std::fs::write(
        root.path().join("page.html"),
        "<a id=\"old\" name=\"old\"></a>\n<a name=\"legacy\"></a>\n",
    )
    .expect("HTML");
    let output = code(root.path(), &["uses", "doc.md", "--json"]);
    let reply: Value = serde_json::from_slice(&output.stdout).expect("outcome");
    assert_eq!(output.status.code(), Some(2), "{reply}");
    assert_eq!(reply["kind"], "incomplete", "{reply}");
    let edges = list(&reply["value"]["formatReferences"]);
    assert_eq!(edges.len(), 2, "{reply}");
    for (edge, (anchor, line, end)) in edges.iter().zip([("old", 6, 23), ("legacy", 7, 26)]) {
        assert_eq!(
            edge["to"],
            json!({"kind":"anchor","file":"page.html","anchor":anchor})
        );
        assert_eq!(
            edge["from"],
            json!({"file":"doc.md","start":{"line":line,"column":10},"end":{"line":line,"column":end}})
        );
    }
    let gaps = list(&reply["coverage"]["gaps"]);
    assert_eq!(gaps.len(), 2, "{reply}");
    assert_eq!(
        gaps[0]["reason"],
        "the Markdown reference label has no definition"
    );
    assert_eq!(gaps[1]["reason"], "the anchor is missing from the document");
    let canonical = code(root.path(), &["refs", "page.html#legacy", "--json"]);
    let anchor: Value = serde_json::from_slice(&canonical.stdout).expect("outcome");
    assert_eq!(canonical.status.code(), Some(2), "{anchor}");
    assert_eq!(list(&anchor["value"]["formatReferences"]), &edges[1..]);
    assert_eq!(
        anchor["value"]["target"],
        json!({"kind":"anchor","file":"page.html","anchor":"legacy"})
    );
}
