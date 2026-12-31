//! `change rewrite` and `change replace` of a stylesheet and a SQL file. Each grammar reads past the statements it cannot
//! read (Tailwind's `@plugin`, a table that tree-sitter-sequel misreads), the matches outside them
//! are rewritten, and the rewritten file must leave no new statement unread. No compiler checks
//! these files, so an applied rewrite is verified by readback.

use std::path::Path;

use serde_json::{Value, json};
use tempfile::TempDir;

use super::replace::replace;
use super::rewrite::rewrite_in;

const STYLESHEET: &str = "@reference \"../layout.css\";\n@plugin \"tailwindcss-animate\";\n.hidden {\n  display: none;\n}\n";

const MIGRATION: &str = "CREATE TABLE \"Note\" (\n    \"id\" TEXT NOT NULL PRIMARY KEY,\n    \"ownerId\" TEXT NOT NULL,\n    CONSTRAINT \"Note_ownerId_fkey\" FOREIGN KEY (\"ownerId\") REFERENCES \"User\" (\"id\") ON DELETE CASCADE ON UPDATE CASCADE\n);\n\nCREATE INDEX \"Note_ownerId_idx\" ON \"Note\"(\"ownerId\");\n";

/// A workspace that holds one file, `file`, with `source`.
fn workspace(file: &str, source: &str) -> TempDir {
    let root = tempfile::tempdir().expect("a workspace");
    std::fs::write(root.path().join(file), source).expect("the file");
    root
}

fn read(root: &Path, file: &str) -> String {
    std::fs::read_to_string(root.join(file)).expect("the file")
}

/// Asserts that a change answered with its edits applied.
fn assert_applied(code: Option<i32>, answer: &Value) {
    assert_eq!(
        (code, &answer["kind"], &answer["value"]["effected"]),
        (Some(0), &json!("answered"), &json!("applied")),
        "{answer}"
    );
}

/// Applies one rewrite to the one file of a new workspace: the exit status, the answer and the
/// file's text afterwards.
fn applied(language: &str, (file, source): (&str, &str), pattern: &str, replacement: &str) -> (Option<i32>, Value, String) {
    let root = workspace(file, source);
    let state = tempfile::tempdir().expect("a state folder");
    let (code, answer) = rewrite_in(
        language,
        root.path(),
        state.path(),
        pattern,
        replacement,
        &["--apply"],
    );
    (code, answer, read(root.path(), file))
}

#[test]
fn a_tailwind_stylesheet_is_rewritten_past_the_statements_its_grammar_cannot_read() {
    let (code, answer, after) = applied(
        "css",
        ("app.css", STYLESHEET),
        "display: none;",
        "display: none !important;",
    );
    assert_applied(code, &answer);
    assert_eq!(
        after,
        STYLESHEET.replace("display: none;", "display: none !important;")
    );
}

#[test]
fn a_sql_migration_is_rewritten_past_the_table_its_grammar_misreads() {
    let (code, answer, after) = applied(
        "sql",
        ("migration.sql", MIGRATION),
        "CREATE INDEX \"Note_ownerId_idx\" ON \"Note\"(\"ownerId\")",
        "CREATE INDEX IF NOT EXISTS \"Note_ownerId_idx\" ON \"Note\"(\"ownerId\")",
    );
    assert_applied(code, &answer);
    assert!(
        after.contains("CREATE INDEX IF NOT EXISTS \"Note_ownerId_idx\""),
        "{after}"
    );
}

#[test]
fn a_stylesheet_rewrite_that_leaves_a_new_statement_unread_is_refused() {
    let (code, answer, after) = applied(
        "css",
        ("app.css", STYLESHEET),
        "display: none;",
        "display: none; {",
    );
    assert_eq!(code, Some(3), "{answer}");
    assert_eq!(
        answer["refusal"]["why"]["kind"],
        json!("rewritten_not_parsed"),
        "{answer}"
    );
    assert_eq!(after, STYLESHEET);
}

#[test]
fn a_tailwind_token_is_replaced_and_applied_without_a_compiler() {
    let source = "@plugin \"tailwindcss-animate\";\n@theme inline {\n  --color-primary: var(--primary);\n}\n";
    let root = workspace("app.css", source);
    let state = tempfile::tempdir().expect("a state folder");
    let new_text = b"--color-primary: oklch(0.5 0.1 250);\n";
    let (code, answer) = replace(
        root.path(),
        state.path(),
        "app.css#--color-primary",
        new_text,
        true,
    );
    assert_applied(code, &answer);
    assert_eq!(
        read(root.path(), "app.css"),
        source.replace("var(--primary)", "oklch(0.5 0.1 250)")
    );
}
