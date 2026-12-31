use serde_json::Value;

use crate::asking::text;
use crate::show_json::show_json;

fn show_file(root: &std::path::Path, file: &str) -> Value {
    let reply = show_json(root, file);
    assert_eq!(reply["kind"], "answered", "{file}: {reply}");
    reply
}

/// A workspace holding one TypeScript file, `store.ts`, with the given source.
fn typescript_file(source: &str) -> tempfile::TempDir {
    let root = tempfile::tempdir().expect("script workspace");
    std::fs::write(root.path().join("store.ts"), source).expect("write the TypeScript file");
    root
}

fn declared(reply: &Value) -> Vec<(String, String)> {
    reply["value"]["outline"]["declarations"]
        .as_array()
        .expect("the declarations of the file")
        .iter()
        .map(|item| {
            (
                item["name"][0].as_str().unwrap_or_default().to_owned(),
                text(&item["declaration"]["kind"]).to_owned(),
            )
        })
        .collect()
}

fn pairs(rows: &[(&str, &str)]) -> Vec<(String, String)> {
    rows.iter()
        .map(|(name, kind)| ((*name).to_owned(), (*kind).to_owned()))
        .collect()
}

#[test]
fn show_outlines_a_python_file_through_its_grammar() {
    let root = tempfile::tempdir().expect("script workspace");
    std::fs::write(
        root.path().join("run.py"),
        "import os\n\nLIMIT = 3\n\ndef area(width, height):\n    return width * height\n\nclass Mailer(Base):\n    retries = 2\n\n    def send(self, to):\n        return to\n",
    )
    .expect("write the Python file");
    let reply = show_file(root.path(), "run.py");
    assert_eq!(
        declared(&reply),
        pairs(&[
            ("LIMIT", "variable"),
            ("area", "function"),
            ("Mailer", "class")
        ]),
        "{reply}"
    );
}

#[test]
fn show_outlines_go_java_and_ruby_files_through_their_grammars() {
    let root = tempfile::tempdir().expect("script workspace");
    let files = [
        (
            "token.go",
            "package token\n\ntype Claims struct{ ID int }\n\nfunc Sign(id int) string { return \"\" }\n",
        ),
        (
            "Pet.java",
            "class Pet {\n  private String name;\n  String name() { return name; }\n}\n",
        ),
        ("message.rb", "class Message\n  def body\n  end\nend\n"),
    ];
    for (file, source) in files {
        std::fs::write(root.path().join(file), source).expect("write the source file");
    }
    assert_eq!(
        declared(&show_file(root.path(), "token.go")),
        pairs(&[("Claims", "struct"), ("Sign", "function")])
    );
    assert_eq!(
        declared(&show_file(root.path(), "Pet.java")),
        pairs(&[("Pet", "class")])
    );
    assert_eq!(
        declared(&show_file(root.path(), "message.rb")),
        pairs(&[("Message", "class")])
    );
}

#[test]
fn show_outlines_a_bash_script_through_its_grammar() {
    let root = tempfile::tempdir().expect("script workspace");
    std::fs::write(
        root.path().join("deploy.sh"),
        "GREETING=hello\ngreet() {\n  echo \"$GREETING\"\n}\n",
    )
    .expect("write the Bash script");
    let reply = show_file(root.path(), "deploy.sh");
    assert_eq!(
        declared(&reply),
        pairs(&[("GREETING", "variable"), ("greet", "function")]),
        "{reply}"
    );
}

#[test]
fn a_sql_template_without_a_declared_dialect_makes_the_show_answer_incomplete_and_names_it() {
    let root = typescript_file("export const schema = sql`CREATE TABLE people (id int);`;\n");
    let reply = show_json(root.path(), "store.ts");
    assert_eq!(reply["kind"], "incomplete", "{reply}");
    let reasons: Vec<&str> = reply["coverage"]["gaps"]
        .as_array()
        .expect("the gaps of an incomplete answer")
        .iter()
        .filter_map(|gap| gap["reason"].as_str())
        .collect();
    assert_eq!(
        reasons,
        ["embedded sql not parsed: unknown dialect"],
        "{reply}"
    );
}

#[test]
fn a_sql_template_with_no_dialect_line_is_read_in_the_dialect_its_project_declares() {
    let root = typescript_file("export const schema = sql`CREATE TABLE people (id int);`;\n");
    std::fs::write(
        root.path().join("drizzle.config.ts"),
        "export default { dialect: 'postgresql', schema: './store.ts' };\n",
    )
    .expect("the project's configuration");
    let reply = show_file(root.path(), "store.ts");
    let regions = reply["value"]["outline"]["regions"]
        .as_array()
        .expect("the regions of the file");
    assert_eq!(regions[0]["reading"]["kind"], "read", "{reply}");
    assert_eq!(
        regions[0]["reading"]["tables"][0]["name"], "people",
        "{reply}"
    );
}

#[test]
fn a_sql_template_with_a_declared_dialect_is_read_and_the_answer_is_complete() {
    let root = typescript_file("export const schema = sql`-- dialect: postgresql\nCREATE TABLE people (id int);`;\n");
    let reply = show_json(root.path(), "store.ts");
    assert_eq!(reply["kind"], "answered", "{reply}");
}

#[test]
fn a_declared_sql_template_shows_its_table_and_column_with_their_places_in_the_file() {
    let root = typescript_file("export const schema = sql`-- dialect: postgresql\nCREATE TABLE people (id int);`;\n");
    let reply = show_file(root.path(), "store.ts");
    let regions = reply["value"]["outline"]["regions"]
        .as_array()
        .expect("the regions of the file");
    assert_eq!(regions.len(), 1, "{reply}");
    assert_eq!(regions[0]["language"], "sql", "{reply}");
    assert_eq!(regions[0]["reading"]["kind"], "read", "{reply}");
    // Line 2 reads `CREATE TABLE people (id int);`: `people` is at columns 14 to 20, `id` at 22 to 24.
    let tables = &regions[0]["reading"]["tables"];
    assert_eq!(tables[0]["name"], "people", "{reply}");
    assert_eq!(
        tables[0]["span"]["start"],
        serde_json::json!({"line": 2, "column": 14}),
        "{reply}"
    );
    assert_eq!(
        tables[0]["span"]["end"],
        serde_json::json!({"line": 2, "column": 20}),
        "{reply}"
    );
    let columns = &regions[0]["reading"]["columns"];
    assert_eq!(columns[0]["table"], "people", "{reply}");
    assert_eq!(columns[0]["name"], "id", "{reply}");
    assert_eq!(
        columns[0]["span"]["start"],
        serde_json::json!({"line": 2, "column": 22}),
        "{reply}"
    );
    assert_eq!(
        columns[0]["span"]["end"],
        serde_json::json!({"line": 2, "column": 24}),
        "{reply}"
    );
}

#[test]
fn a_sql_template_that_is_not_read_is_a_named_region_not_read_in_the_outline() {
    let root = typescript_file("export const schema = sql`CREATE TABLE people (id int);`;\n");
    let reply = show_json(root.path(), "store.ts");
    assert_eq!(reply["kind"], "incomplete", "{reply}");
    let region = &reply["value"]["outline"]["regions"][0];
    assert_eq!(region["reading"]["kind"], "not_read", "{reply}");
    assert_eq!(
        region["reading"]["reason"], "embedded sql not parsed: unknown dialect",
        "{reply}"
    );
}
