//! The plan of a replacement in a stylesheet or a SQL file: what the format reader names is the
//! replaced extent, the new text must declare the name there, and the file must leave no new
//! statement unread.

use std::path::Path;

use code_contract::{ChangeRefusal, Refusal, SymbolName, WorkspacePath};

use super::{FormatTarget, format_replacing};
use crate::change::Replacing;
use crate::syntax::formats::Format;

const STYLESHEET: &str = "@reference \"../layout.css\";\n\n.bg-up {\n  background-color: var(--up);\n}\n\n@theme inline {\n  --color-primary: var(--primary);\n}\n";

const MIGRATION: &str = "-- dialect: postgresql\nCREATE TABLE IF NOT EXISTS \"Vote\" (\n  \"chatId\" uuid NOT NULL\n);\n\nCREATE TABLE IF NOT EXISTS \"Chat\" (\n  \"id\" uuid PRIMARY KEY NOT NULL\n);\n";

/// The file at `path`, its format and the name asked about.
fn named(path: &str, name: &str) -> (WorkspacePath, Format, SymbolName) {
    (
        WorkspacePath::parse(path).expect("a path of the workspace"),
        Format::of(Path::new(path)).expect("a format file"),
        SymbolName::new(vec![name.to_owned()]).expect("a name"),
    )
}

/// The plan of replacing `name` in `source`, a file at `path`, and the file's text afterwards.
fn plan(path: &str, source: &str, name: &str, new_text: &str) -> (Result<Replacing, Refusal>, String) {
    let (file, format, name) = named(path, name);
    let target = FormatTarget { file: &file, text: source, sql: None, name: &name, line: None };
    let planned = format_replacing(format, &target, new_text);
    let after = planned.as_ref().map_or_else(
        |_| source.to_owned(),
        |replacing| {
            crate::change::splice::splice(source, &file, std::slice::from_ref(&replacing.edit)).expect("the edit splices")
        },
    );
    (planned, after)
}

/// Whether the plan was refused because the new text does not stand in its place.
fn not_parsed(result: &Result<Replacing, Refusal>) -> bool {
    matches!(
        result,
        Err(Refusal::ChangeRefused { why: ChangeRefusal::ReplacementNotParsed { .. } })
    )
}

#[test]
fn a_class_is_replaced_with_the_rule_whose_selector_names_it() {
    let new = ".bg-up {\n  background-color: var(--up); /* kept */\n}";
    let (planned, after) = plan("app.css", STYLESHEET, "bg-up", new);
    assert!(planned.is_ok(), "{planned:?}", planned = planned.err());
    assert_eq!(
        after,
        STYLESHEET.replace("var(--up);\n}", "var(--up); /* kept */\n}")
    );
}

#[test]
fn a_custom_property_is_replaced_by_its_declaration() {
    let (planned, after) = plan(
        "app.css",
        STYLESHEET,
        "--color-primary",
        "--color-primary: oklch(0.5 0.1 250);\n",
    );
    assert!(planned.is_ok(), "{planned:?}", planned = planned.err());
    assert_eq!(
        after,
        STYLESHEET.replace("var(--primary)", "oklch(0.5 0.1 250)")
    );
}

#[test]
fn a_table_is_replaced_by_its_statement_and_keeps_one_semicolon() {
    let new = "CREATE TABLE IF NOT EXISTS \"Vote\" (\n  \"chatId\" uuid NOT NULL -- kept\n);\n";
    let (planned, after) = plan("schema.sql", MIGRATION, "Vote", new);
    assert!(planned.is_ok(), "{planned:?}", planned = planned.err());
    assert_eq!(
        after,
        MIGRATION.replace(
            "NOT NULL\n);\n\nCREATE TABLE IF NOT EXISTS \"Chat\"",
            "NOT NULL -- kept\n);\n\nCREATE TABLE IF NOT EXISTS \"Chat\""
        )
    );
}

#[test]
fn a_new_text_that_does_not_declare_the_name_in_its_place_is_refused() {
    let (planned, _) = plan(
        "app.css",
        STYLESHEET,
        "bg-up",
        ".bg-down {\n  color: red;\n}",
    );
    assert!(not_parsed(&planned), "{:?}", planned.err());
    let (planned, _) = plan(
        "schema.sql",
        MIGRATION,
        "Vote",
        "CREATE TABLE \"Ballot\" (\"id\" uuid);",
    );
    assert!(not_parsed(&planned), "{:?}", planned.err());
}

#[test]
fn a_new_text_that_leaves_a_statement_unread_is_refused() {
    let (planned, _) = plan(
        "app.css",
        STYLESHEET,
        "bg-up",
        ".bg-up {\n  color: red;\n}\n@plugin \"x\";",
    );
    assert!(not_parsed(&planned), "{:?}", planned.err());
}

/// The text of `source`, a file at `path`, once the declaration of `name` is deleted.
fn deleted(path: &str, source: &str, name: &str) -> String {
    let (file, format, name) = named(path, name);
    let target = FormatTarget { file: &file, text: source, sql: None, name: &name, line: None };
    let edit = super::format_deleting(format, &target).expect("the declaration is deleted");
    crate::change::splice::splice(source, &file, &[edit]).expect("the edit splices")
}

#[test]
fn a_deleted_custom_property_takes_its_line_with_it() {
    let after = deleted("app.css", STYLESHEET, "--color-primary");
    assert_eq!(
        after,
        STYLESHEET.replace("  --color-primary: var(--primary);\n", "")
    );
}

#[test]
fn a_deleted_table_takes_its_statement_and_semicolon() {
    let after = deleted("schema.sql", MIGRATION, "Vote");
    assert_eq!(
        after,
        MIGRATION.replace(
            "CREATE TABLE IF NOT EXISTS \"Vote\" (\n  \"chatId\" uuid NOT NULL\n);\n",
            ""
        )
    );
}
