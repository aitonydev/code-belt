//! Declaration search agrees with independently keyed outline names and source positions.

use serde_json::{Value, json};

use crate::keys::workspace;

use super::one_examined_file;

fn declaration<'a>(nodes: &'a Value, name: &Value) -> Option<&'a Value> {
    nodes.as_array()?.iter().find_map(|node| {
        (node["name"] == *name)
            .then_some(node)
            .or_else(|| declaration(&node["members"], name))
    })
}

fn agree(file: &str, source: &str, name: &[&str], start: (u32, u32)) {
    let root = workspace(&[(file, source)], false);
    if std::path::Path::new(file)
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("rs"))
    {
        std::fs::write(
            root.path().join("Cargo.toml"),
            "[package]\nname = \"admission-key\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
        )
        .expect("a Rust fixture manifest");
        let lock = std::process::Command::new("cargo")
            .args(["generate-lockfile", "--offline"])
            .current_dir(root.path())
            .output()
            .expect("prepare the locked Rust fixture");
        assert!(lock.status.success(), "{lock:?}");
    }
    let shown = one_examined_file(root.path(), &["show", file, "--json"]);
    let found = one_examined_file(
        root.path(),
        &["find", name.last().expect("a keyed name"), "--json"],
    );
    let expected = json!(name);
    let declared = declaration(&shown["value"]["outline"]["declarations"], &expected).expect("the keyed outline declaration");
    let matches = found["value"]["found"]
        .as_array()
        .expect("declaration matches");
    assert_eq!(matches.len(), 1, "{found}");
    assert_eq!(matches[0]["name"], expected, "{found}");
    let span = &declared["declaration"]["span"];
    assert_eq!(span["file"], file, "{shown}");
    assert_eq!(
        span["start"],
        json!({"line":start.0,"column":start.1}),
        "{shown}"
    );
    assert_eq!(matches[0]["declaration"]["span"], *span, "{found}");
}

#[test]
fn escaped_typescript_search_and_outline_agree_on_the_decoded_declaration() {
    agree(
        "src/escaped.ts",
        "export const \\u0061bc = 1;\n",
        &["abc"],
        (1, 14),
    );
}

#[test]
fn escaped_javascript_search_and_outline_agree_on_the_decoded_declaration() {
    agree(
        "src/escaped.js",
        "export const \\u0061bc = 1;\n",
        &["abc"],
        (1, 14),
    );
}

#[test]
fn escaped_tsx_search_and_outline_agree_on_the_decoded_declaration() {
    agree(
        "src/escaped.tsx",
        "export const \\u0061bc = 1;\n",
        &["abc"],
        (1, 14),
    );
}

#[test]
fn escaped_jsx_search_and_outline_agree_on_the_decoded_declaration() {
    agree(
        "src/escaped.jsx",
        "export const \\u0061bc = 1;\n",
        &["abc"],
        (1, 14),
    );
}

#[test]
fn rust_search_and_outline_agree_on_the_keyed_declaration() {
    agree("src/lib.rs", "pub fn needle() {}\n", &["needle"], (1, 8));
}

#[test]
fn python_search_and_outline_agree_on_the_keyed_declaration() {
    agree(
        "src/needle.py",
        "def needle():\n    return 1\n",
        &["needle"],
        (1, 5),
    );
}

#[test]
fn html_search_and_outline_agree_on_the_keyed_declaration() {
    agree(
        "src/page.html",
        "<div id=\"needle\"></div>\n",
        &["div", "needle"],
        (1, 10),
    );
}

#[test]
fn css_search_and_outline_agree_on_the_keyed_declaration() {
    agree(
        "src/site.css",
        "needle { color: red; }\n",
        &["needle"],
        (1, 1),
    );
}

#[test]
fn sql_search_and_outline_agree_on_the_keyed_declaration() {
    agree(
        "src/tables.sql",
        "-- dialect: postgresql\nCREATE TABLE needle (id int);\n",
        &["needle"],
        (2, 14),
    );
}

#[test]
fn markdown_search_and_outline_agree_on_the_keyed_declaration() {
    agree("src/guide.md", "# needle\n", &["needle"], (1, 3));
}
