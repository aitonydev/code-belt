use serde_json::json;

use crate::asking::list;
use crate::graph::answer;

#[test]
fn unread_anchor_names_and_encoded_html_links_leave_format_evidence_incomplete() {
    let root = tempfile::tempdir().expect("a document workspace");
    for (file, source) in [
        ("doc.md", "[html](guide.html#a%26b) [css](guide.css#setup)"),
        ("guide.html", r#"<p id="a&amp;b">Guide</p>"#),
        ("guide.css", "#setup { color: red; }"),
        ("index.html", r#"<a href="guide&#46;html">Guide</a>"#),
    ] {
        std::fs::write(root.path().join(file), source).expect("a format source");
    }
    for (file, count) in [("doc.md", 3), ("index.html", 1)] {
        let reply = answer(root.path(), &["uses", file, "--json"], 2);
        let gaps = list(&reply["coverage"]["gaps"]);
        assert_eq!(gaps.len(), count, "{reply}");
        assert!(
            gaps.iter()
                .all(|gap| { gap["kind"] == "no_verdict" && gap.get("missingTarget").is_none() }),
            "{reply}"
        );
    }
    std::fs::write(root.path().join("guide.html"), "<p>Guide</p>").expect("an ordinary target");
    for operation in ["refs", "can-delete"] {
        let reply = answer(root.path(), &[operation, "guide.html", "--json"], 2);
        assert!(
            list(&reply["coverage"]["gaps"])
                .iter()
                .any(|gap| gap["file"] == "index.html" && gap.get("missingTarget").is_none()),
            "{reply}"
        );
    }
    std::fs::write(
        root.path().join("index.html"),
        r#"<a href="guide.html?a=1&b=2">Guide</a><a href="https://example.org/?a=1&amp;b=2">External</a>"#,
    )
    .expect("ordinary local and external links");
    let reply = answer(root.path(), &["uses", "index.html", "--json"], 0);
    let references = list(&reply["value"]["formatReferences"]);
    assert_eq!(references.len(), 1, "{reply}");
    assert_eq!(
        references[0]["to"],
        json!({"kind":"file","file":"guide.html"})
    );

    std::fs::write(
        root.path().join("guide.html"),
        r#"<p id="a&amp;b">Guide</p>"#,
    )
    .expect("an encoded anchor");
    let reply = answer(root.path(), &["refs", "guide.html#a&b", "--json"], 3);
    assert_eq!(reply["refusal"]["kind"], "target_file_not_read", "{reply}");
}

#[test]
fn encoded_markdown_destinations_leave_navigation_and_deletion_incomplete() {
    let root = tempfile::tempdir().expect("a document workspace");
    for (file, source) in [
        ("guide.md", "# Guide\n"),
        ("inline.md", "[guide](guide&#46;md)\n"),
        ("definition.md", "[guide][setup]\n\n[setup]: guide&#46;md\n"),
    ] {
        std::fs::write(root.path().join(file), source).expect("a document");
    }
    for (file, line, column) in [("inline.md", 1, 9), ("definition.md", 3, 10)] {
        let reply = answer(root.path(), &["uses", file, "--json"], 2);
        assert_eq!(
            reply["coverage"]["gaps"],
            json!([{
                "kind":"no_verdict",
                "file":file,
                "at":[{"line":line,"column":column}],
                "reason":"the Markdown link contains a character reference"
            }]),
            "{reply}"
        );
    }
    for operation in ["refs", "can-delete"] {
        let reply = answer(root.path(), &[operation, "guide.md", "--json"], 2);
        let gaps = list(&reply["coverage"]["gaps"]);
        assert_eq!(gaps.len(), 2, "{reply}");
        assert!(gaps.iter().all(|gap| gap.get("missingTarget").is_none()));
    }
}

#[test]
fn sql_relations_outside_the_table_outline_do_not_prove_table_absence() {
    for (schema, untyped_lines, missing) in [
        (
            "CREATE VIEW people AS SELECT 1 AS id;\n",
            &[3_u64][..],
            "genuinely_missing",
        ),
        (
            "SELECT 1 AS id INTO people;\n",
            &[2, 3][..],
            "genuinely_missing",
        ),
        (
            "CREATE TABLE sales.people (id int);\nSET search_path TO sales;\n",
            &[4][..],
            "other.people",
        ),
    ] {
        let root = tempfile::tempdir().expect("a SQL workspace");
        std::fs::write(
            root.path().join("tables.sql"),
            format!("-- dialect: postgresql\n{schema}SELECT 1 FROM people;\nSELECT 1 FROM {missing};\n"),
        )
        .expect("a migration");
        let reply = answer(root.path(), &["uses", "tables.sql", "--json"], 2);
        let gaps = list(&reply["coverage"]["gaps"]);
        let (control, uncertain) = gaps.split_last().expect("a genuine missing target");
        let lines: Vec<_> = uncertain
            .iter()
            .map(|gap| {
                assert_eq!(gap["kind"], "no_verdict", "{reply}");
                assert!(gap.get("missingTarget").is_none(), "{reply}");
                gap["at"][0]["line"].as_u64().expect("the occurrence line")
            })
            .collect();
        assert_eq!(lines, untyped_lines, "{schema}: {reply}");
        assert_eq!(
            control["missingTarget"],
            json!({"kind":"sql_table","file":"tables.sql","name":missing})
        );
    }
}

#[test]
fn a_prior_schema_qualified_alter_leaves_an_unqualified_column_binding_open() {
    let root = tempfile::tempdir().expect("a SQL workspace");
    std::fs::write(
        root.path().join("tables.sql"),
        concat!(
            "-- dialect: postgresql\n",
            "CREATE TABLE people (id int);\n",
            "SELECT p.nick FROM people AS p;\n",
            "ALTER TABLE public.people ADD COLUMN nick text;\n",
            "SELECT p.nick FROM people AS p;\n",
        ),
    )
    .expect("a migration");
    let reply = answer(root.path(), &["uses", "tables.sql", "--json"], 2);
    let gaps = list(&reply["coverage"]["gaps"]);
    let lines: Vec<_> = gaps
        .iter()
        .map(|gap| gap["at"][0]["line"].as_u64())
        .collect();
    // `public.people` is `people` in PostgreSQL's default schema, so the ALTER on line 4 is read.
    assert_eq!(lines, [Some(3), Some(5)], "{reply}");
    assert_eq!(
        gaps[0]["missingTarget"],
        json!({"kind":"sql_column","file":"tables.sql","table":"people","name":"nick"})
    );
    assert_eq!(gaps[1]["kind"], "no_verdict", "{reply}");
    assert!(gaps[1].get("missingTarget").is_none(), "{reply}");
}
