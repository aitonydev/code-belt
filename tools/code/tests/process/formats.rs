use std::path::Path;

use serde_json::{Value, json};

use crate::asking::{code, keyed, list, place, text, workspace_root};

fn format_references(answer: &Value) -> std::collections::BTreeSet<String> {
    list(&answer["formatReferences"])
        .iter()
        .map(|reference| place(&reference["from"]))
        .collect()
}

const FORMATS: [(&str, &str); 6] = [
    (
        include_str!("../fixtures/formats/page.key.json"),
        include_str!("../fixtures/formats/page.html"),
    ),
    (
        include_str!("../fixtures/formats/site.key.json"),
        include_str!("../fixtures/formats/site.css"),
    ),
    (
        include_str!("../fixtures/formats/schema.key.json"),
        include_str!("../fixtures/formats/schema.sql"),
    ),
    (
        include_str!("../fixtures/formats/settings.key.json"),
        include_str!("../fixtures/formats/settings.json"),
    ),
    (
        include_str!("../fixtures/formats/pipeline.key.json"),
        include_str!("../fixtures/formats/pipeline.yaml"),
    ),
    (
        include_str!("../fixtures/formats/guide.key.json"),
        include_str!("../fixtures/formats/guide.md"),
    ),
];

fn fixture() -> (tempfile::TempDir, Vec<Value>) {
    let root = tempfile::tempdir().expect("format fixture workspace");
    let keys = FORMATS
        .iter()
        .map(|(key, source)| {
            let key: Value = serde_json::from_str(key).expect("format key");
            std::fs::write(root.path().join(text(&key["file"])), source).expect("format source");
            key
        })
        .collect();
    (root, keys)
}

fn answer(root: &Path, arguments: &[&str]) -> Value {
    let (command, request) = arguments.split_first().expect("one operation");
    let output = crate::asking::command()
        .arg(command)
        .arg("--workspace")
        .arg(root)
        .args(request)
        .output()
        .expect("run Code Belt");
    let reply = serde_json::from_slice::<Value>(&output.stdout);
    assert!(
        reply.is_ok(),
        "{arguments:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let reply = reply.expect("Code Belt returns one outcome");
    assert_eq!(reply["kind"], "answered", "{arguments:?}: {reply}");
    assert_eq!(output.status.code(), Some(0), "{arguments:?}: {reply}");
    reply["value"].clone()
}

fn row(name: &Value, declaration: &Value) -> Value {
    let qualified = list(name).iter().map(text).collect::<Vec<_>>().join(".");
    json!([qualified, declaration["kind"], place(&declaration["span"])])
}

fn outline(declarations: &Value, rows: &mut Vec<Value>) {
    for item in list(declarations) {
        rows.push(row(&item["name"], &item["declaration"]));
        outline(&item["members"], rows);
    }
}

/// Each key of the formats finds and shows the declaration it names, with the outline of its file.
fn assert_outlines_equal_their_keys(root: &tempfile::TempDir, keys: &[Value]) {
    for key in keys {
        let file = text(&key["file"]);
        let name = text(&key["name"]);
        let mut declared = Vec::new();
        let shown = answer(root.path(), &["show", file, "--json"]);
        outline(&shown["outline"]["declarations"], &mut declared);
        assert_eq!(declared, list(&key["declarations"]), "{file}");

        let expected = declared
            .iter()
            .find(|row| text(&row[0]).rsplit('.').next() == Some(name))
            .expect("keyed declaration");
        let found = answer(root.path(), &["find", "--json", "--", name]);
        let found = list(&found["found"])
            .iter()
            .map(|found| row(&found["name"], &found["declaration"]))
            .collect::<Vec<_>>();
        assert_eq!(&found, std::slice::from_ref(expected), "{file}");

        let target = format!("{file}#{}", text(&expected[0]));
        let shown = answer(root.path(), &["show", &target, "--json"]);
        let symbol = &shown["symbol"];
        let shown = list(&symbol["declarations"]);
        assert_eq!(shown.len(), 1, "{target}");
        assert_eq!(&row(&symbol["name"], &shown[0]["declaration"]), expected);
        assert!(!text(&shown[0]["source"]).is_empty(), "{target}");
    }
}

/// Whether a key names a JSON or YAML file, whose `show` reads its schema findings through a
/// language server that the push tier does not provision.
fn reads_schema_server(key: &Value) -> bool {
    matches!(
        Path::new(text(&key["file"]))
            .extension()
            .and_then(|extension| extension.to_str()),
        Some("json" | "yaml")
    )
}

#[test]
fn outlines_without_a_schema_server_find_and_show_equal_their_keys() {
    let (root, keys) = fixture();
    let keys = keys
        .into_iter()
        .filter(|key| !reads_schema_server(key))
        .collect::<Vec<_>>();
    assert_outlines_equal_their_keys(&root, &keys);
}

#[test]
#[ignore = "requires the pinned JSON and YAML language server bundles in CODE_BELT_JSON_SERVER_DIR and CODE_BELT_YAML_SERVER_DIR"]
fn schema_format_outlines_find_and_show_equal_their_keys() {
    let (root, keys) = fixture();
    let keys = keys
        .into_iter()
        .filter(reads_schema_server)
        .collect::<Vec<_>>();
    assert_eq!(keys.len(), 2, "one JSON and one YAML format");
    assert_outlines_equal_their_keys(&root, &keys);
}

#[test]
fn json_keys_with_dots_and_literal_escapes_have_distinct_selectors() {
    let (root, _) = fixture();
    for (part, source) in [
        ("a%2Eb", r#"    "a.b": 1,"#),
        ("a%252Eb", r#"    "a%2Eb": 2,"#),
    ] {
        let target = format!("settings.json#service.{part}");
        let found = answer(root.path(), &["find", part, "--json"]);
        let found = list(&found["found"]);
        assert_eq!(found.len(), 1, "{target}");
        assert_eq!(found[0]["name"], json!(["service", part]));
        let shown = answer(root.path(), &["show", &target, "--json"]);
        let declarations = list(&shown["symbol"]["declarations"]);
        assert_eq!(declarations.len(), 1, "{target}");
        assert_eq!(declarations[0]["source"], source);
    }
}

#[test]
fn describe_explains_how_to_write_format_symbols() {
    let output = crate::asking::command()
        .arg("describe")
        .output()
        .expect("describe");
    assert!(output.status.success(), "{output:?}");
    let described = String::from_utf8(output.stdout).expect("UTF-8 description");
    for rule in [
        "A dot separates name parts.",
        "Encode dots, whitespace, control characters and literal percent signs within each part as uppercase percent-encoded UTF-8 bytes.",
        "Use a lone % for an empty key.",
        "a.b becomes a%2Eb, and a%2Eb becomes a%252Eb.",
        "Show gives the original spelling in the source.",
    ] {
        assert!(described.contains(rule), "missing rule: {rule}");
    }
}

#[test]
fn show_names_a_missing_or_unsupported_sql_dialect() {
    let root = tempfile::tempdir().expect("SQL fixture workspace");
    for (text, dialect) in [
        ("CREATE TABLE people (id int);\n", Value::Null),
        (
            "-- dialect: fictional\nCREATE TABLE people (id int);\n",
            json!("fictional"),
        ),
    ] {
        std::fs::write(root.path().join("schema.sql"), text).expect("SQL fixture");
        let output = code(root.path(), &["show", "schema.sql", "--json"]);
        let reply: Value = serde_json::from_slice(&output.stdout).expect("outcome");
        assert_eq!(reply["kind"], "incomplete", "{reply}");
        assert_eq!(output.status.code(), Some(2), "{reply}");
        assert_eq!(
            reply["coverage"]["gaps"],
            json!([{"kind":"unknown_sql_dialect","file":"schema.sql","dialect":dialect}]),
        );
    }
}

#[test]
fn find_marks_an_unparsed_file_with_an_escaped_candidate() {
    let root = tempfile::tempdir().expect("JSON fixture workspace");
    std::fs::write(root.path().join("bad.json"), r#"{"\u006eame":}"#).expect("broken source");
    let output = code(root.path(), &["find", "name", "--json"]);
    let reply: Value = serde_json::from_slice(&output.stdout).expect("outcome");
    assert_eq!(output.status.code(), Some(2), "{reply}");
    assert_eq!(
        reply["coverage"]["gaps"][0]["kind"], "unparsed_file",
        "{reply}"
    );
    assert_eq!(reply["coverage"]["gaps"][0]["file"], "bad.json", "{reply}");
}
#[test]
fn format_references_equal_their_keys() {
    let (root, keys) = fixture();
    for key in keys.iter().filter(|key| key.get("references").is_some()) {
        let file = text(&key["file"]);
        let name = text(&key["name"]);
        let target = format!("{file}#{name}");
        let actual = answer(root.path(), &["refs", &target, "--json"]);
        let expected = match file {
            "site.css" => json!({"kind":"css_custom_property", "file":file, "name":name}),
            "schema.sql" => json!({"kind":"sql_table", "file":file, "name":name}),
            _ => json!({"kind":"anchor", "file":file, "anchor":name}),
        };
        assert_eq!(actual["target"], expected);
        assert_eq!(
            format_references(&actual),
            keyed(&key["references"]),
            "{target}"
        );
        for reference in list(&actual["formatReferences"]) {
            assert_eq!(reference["to"], expected);
        }
    }
}

#[test]
fn file_references_include_css_urls_and_links_to_document_anchors() {
    let (root, _) = fixture();
    std::fs::write(
        root.path().join("unrelated.md"),
        "[unrelated](guide.md#not-selected)\n",
    )
    .expect("a missing anchor outside the selected target");
    for (target, expected) in [
        ("page.html", &["guide.md:3:8", "site.css:6:20"][..]),
        ("page.html#entry", &["guide.md:3:8"][..]),
        ("guide.md#install-1", &["guide.md:3:37"][..]),
    ] {
        let actual = answer(root.path(), &["refs", target, "--json"]);
        let expected = expected
            .iter()
            .map(|site| (*site).to_owned())
            .collect::<std::collections::BTreeSet<_>>();
        assert_eq!(format_references(&actual), expected, "{target}");
    }
}

#[test]
fn format_uses_include_css_urls_and_document_links() {
    let (root, _) = fixture();
    for (target, expected) in [
        ("site.css", &["site.css:5:14", "site.css:6:20"][..]),
        ("guide.md", &["guide.md:3:8", "guide.md:3:37"][..]),
        ("schema.sql#visits", &["schema.sql:3:64"][..]),
    ] {
        let actual = answer(root.path(), &["uses", target, "--json"]);
        let places = list(&actual["formatReferences"])
            .iter()
            .map(|site| place(&site["from"]))
            .collect::<Vec<_>>();
        assert_eq!(places, expected, "{target}");
    }
}

#[test]
fn document_uses_does_not_read_unrelated_sql() {
    let (root, _) = fixture();
    std::fs::write(root.path().join("outside.sql"), "SELECT 1;\n").expect("unrelated SQL");
    let outcome = answer(root.path(), &["uses", "guide.md", "--json"]);
    assert_eq!(
        format_references(&outcome),
        ["guide.md:3:8", "guide.md:3:37"]
            .into_iter()
            .map(str::to_owned)
            .collect()
    );
}

#[test]
fn describe_reports_the_locked_format_grammar_versions() {
    let output = std::process::Command::new("cargo")
        .args(["metadata", "--locked", "--offline", "--format-version", "1"])
        .current_dir(workspace_root())
        .output()
        .expect("read locked package metadata");
    assert!(output.status.success(), "{output:?}");
    let metadata: Value = serde_json::from_slice(&output.stdout).expect("package metadata");
    let output = crate::asking::command()
        .args(["describe", "--json"])
        .output()
        .expect("describe");
    assert!(output.status.success(), "{output:?}");
    let described: Value = serde_json::from_slice(&output.stdout).expect("description");
    for (language, source, program) in [
        ("html", "syntax", "tree-sitter-html"),
        ("css", "syntax", "tree-sitter-css"),
        ("sql", "syntax", "tree-sitter-sequel"),
        ("sql", "language_provider", "sqlparser"),
        ("json", "syntax", "tree-sitter-json"),
        ("yaml", "syntax", "tree-sitter-yaml"),
        ("markdown", "syntax", "tree-sitter-md"),
    ] {
        let versions = list(&metadata["packages"])
            .iter()
            .filter(|package| package["name"] == program)
            .map(|package| text(&package["version"]))
            .collect::<Vec<_>>();
        let [version] = versions.as_slice() else {
            panic!("expected one locked version of {program}: {versions:?}")
        };
        let offered = list(&described["evidence"]["matrix"])
            .iter()
            .find(|row| row["language"] == language)
            .and_then(|row| {
                list(&row["sources"])
                    .iter()
                    .find(|row| row["source"] == source)
            })
            .expect("source offered by the language");
        assert_eq!(
            offered["status"]["program"],
            json!({"name":program,"version":version})
        );
    }
}

#[test]
fn format_batches_preserve_declarations_and_gaps_in_file_order() {
    let root = tempfile::tempdir().expect("format workspace");
    for n in 0..16 {
        let data: &[u8] = match n {
            2 | 9 | 12..=15 => br#"{"needle":}"#,
            5 => &[0xff],
            _ => br#"{"needle":0}"#,
        };
        std::fs::write(root.path().join(format!("{n:02}.json")), data).unwrap();
    }
    let output = code(root.path(), &["find", "needle", "--json"]);
    let reply: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(output.status.code(), Some(2), "{reply}");
    let gaps = list(&reply["coverage"]["gaps"])
        .iter()
        .map(|g| text(&g["file"]))
        .collect::<Vec<_>>();
    assert_eq!(
        gaps,
        [
            "02.json", "05.json", "09.json", "12.json", "13.json", "14.json", "15.json"
        ]
    );
    let files = list(&reply["value"]["found"])
        .iter()
        .map(|r| text(&r["declaration"]["span"]["file"]))
        .collect::<Vec<_>>();
    assert_eq!(
        files,
        [
            "00.json", "01.json", "03.json", "04.json", "06.json", "07.json", "08.json", "10.json", "11.json"
        ]
    );
}
