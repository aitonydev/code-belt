//! The tables of an ORM schema through the built executable. The project's own `drizzle-kit` and
//! `prisma` are stand-ins that print the DDL of their schema, so these cases hold what Code Belt does
//! with the tool's answer; the real tools are run on real projects.

use serde_json::{Value, json};

use super::stylesheets::answer as ask;

const MIGRATION: &str = "-- dialect: postgresql\nCREATE TABLE app_posts (id int);\nCREATE TABLE people (id int);\n";
/// The tool's entry point: it checks its arguments as Code Belt must give them, then prints its DDL.
const DRIZZLE_KIT: &str = "if (process.argv.slice(2).join(' ') !== 'export --config drizzle.config.ts --sql') { console.error('bad arguments ' + process.argv.slice(2)); process.exit(2); }\nconsole.log('CREATE TABLE \"app_posts\" (\"id\" integer);');\n";

fn write(root: &std::path::Path, name: &str, content: &str) {
    let path = root.join(name);
    std::fs::create_dir_all(path.parent().expect("a parent")).expect("a folder");
    std::fs::write(path, content).expect("a file");
}

fn install(root: &std::path::Path, package: &str, version: &str, entry: &str, program: &str) {
    write(
        root,
        &format!("node_modules/{package}/package.json"),
        &json!({"name": package, "version": version, "bin": {package: entry}}).to_string(),
    );
    write(root, &format!("node_modules/{package}/{entry}"), program);
}

fn drizzle_project(installed: Option<&str>) -> tempfile::TempDir {
    let root = tempfile::tempdir().expect("a project");
    write(root.path(), "db/0000.sql", MIGRATION);
    write(
        root.path(),
        "drizzle.config.ts",
        "export default { dialect: \"postgresql\", schema: \"./schema.ts\" };\n",
    );
    write(
        root.path(),
        "schema.ts",
        "const table = pgTableCreator((name) => `app_${name}`);\nexport const posts = table(\"posts\", {});\n",
    );
    if let Some(program) = installed {
        install(root.path(), "drizzle-kit", "0.31.11", "bin.cjs", program);
    }
    root
}

/// The reason of the one gap of the answer, which must be a gap of `file`.
fn only_gap_in(reply: &Value, file: &str) -> String {
    let found = gaps(reply);
    assert_eq!(found.len(), 1, "{reply}");
    let (at, reason) = found.first().expect("one gap");
    assert_eq!(at, file, "{reply}");
    reason.clone()
}

fn gaps(reply: &Value) -> Vec<(String, String)> {
    crate::asking::list(&reply["coverage"]["gaps"])
        .iter()
        .map(|gap| {
            (
                crate::asking::text(&gap["file"]).to_owned(),
                crate::asking::text(&gap["reason"]).to_owned(),
            )
        })
        .collect()
}

#[test]
fn a_table_that_the_orm_tool_declares_and_no_source_writes_is_not_a_yes() {
    let root = drizzle_project(Some(DRIZZLE_KIT));
    let reply = ask(
        root.path(),
        &["can-delete", "db/0000.sql#app_posts", "--json"],
        2,
    );
    assert_eq!(reply["kind"], "incomplete", "{reply}");
    let reason = only_gap_in(&reply, "drizzle.config.ts");
    assert!(
        reason.contains("drizzle-kit 0.31.11 declares the table app_posts"),
        "{reason}"
    );
}

#[test]
fn a_table_that_the_orm_tool_does_not_declare_is_still_a_yes_when_nothing_names_it() {
    let root = drizzle_project(Some(DRIZZLE_KIT));
    let reply = ask(
        root.path(),
        &["can-delete", "db/0000.sql#people", "--json"],
        0,
    );
    assert_eq!(reply["kind"], "answered", "{reply}");
}

#[test]
fn an_orm_whose_tool_is_not_installed_or_fails_leaves_a_table_that_no_source_writes_unanswered() {
    let missing = drizzle_project(None);
    let reply = ask(
        missing.path(),
        &["can-delete", "db/0000.sql#people", "--json"],
        2,
    );
    let reason = only_gap_in(&reply, "drizzle.config.ts");
    assert!(reason.contains("drizzle-kit is not installed"), "{reason}");
    let failing = drizzle_project(Some("console.error('no config'); process.exit(1);\n"));
    let reply = ask(
        failing.path(),
        &["can-delete", "db/0000.sql#people", "--json"],
        2,
    );
    assert!(
        gaps(&reply)[0]
            .1
            .contains("drizzle-kit 0.31.11 failed: no config"),
        "{reply}"
    );
}

#[test]
fn a_table_call_in_a_source_is_a_reference_and_the_tool_is_not_asked() {
    let root = drizzle_project(Some("process.exit(1);\n"));
    write(
        root.path(),
        "posts.ts",
        "export const posts = pgTable(\"app_posts\", {});\n",
    );
    let reply = ask(root.path(), &["refs", "db/0000.sql#app_posts", "--json"], 0);
    assert_eq!(reply["kind"], "answered", "{reply}");
    assert_eq!(
        crate::asking::list(&reply["value"]["formatReferences"]).len(),
        1,
        "{reply}"
    );
}

const PRISMA: &str = "if (process.argv.slice(2).join(' ') !== 'migrate diff --from-empty --to-schema-datamodel schema.prisma --script') { console.error('bad arguments ' + process.argv.slice(2)); process.exit(2); }\nconsole.log('CREATE TABLE \"_AToB\" (\"A\" integer);');\nconsole.log('CREATE TABLE \"A\" (\"id\" integer);');\n";

fn prisma_project(version: &str) -> tempfile::TempDir {
    let root = tempfile::tempdir().expect("a project");
    write(
        root.path(),
        "db/0000.sql",
        "CREATE TABLE \"_AToB\" (\"A\" int);\nCREATE TABLE \"B\" (id int);\n",
    );
    write(
        root.path(),
        "schema.prisma",
        "datasource db {\n  provider = \"sqlite\"\n}\nmodel A {\n  id Int\n  bs B[]\n}\nmodel B {\n  id Int\n  as A[]\n}\n",
    );
    install(root.path(), "prisma", version, "build.js", PRISMA);
    root
}

#[test]
fn an_implicit_many_to_many_table_that_prisma_declares_has_no_model_and_is_not_a_yes() {
    let root = prisma_project("6.19.2");
    let reply = ask(
        root.path(),
        &["can-delete", "db/0000.sql#_AToB", "--json"],
        2,
    );
    let reasons: Vec<_> = gaps(&reply)
        .into_iter()
        .filter(|(file, _)| file == "schema.prisma")
        .collect();
    assert!(
        reasons
            .iter()
            .any(|(_, reason)| reason.contains("prisma 6.19.2 declares the table _AToB")),
        "{reply}"
    );
}

#[test]
fn a_prisma_major_that_code_has_not_run_is_named_and_not_guessed() {
    let root = prisma_project("7.0.0");
    let reply = ask(
        root.path(),
        &["can-delete", "db/0000.sql#_AToB", "--json"],
        2,
    );
    assert!(
        gaps(&reply)
            .iter()
            .any(|(_, reason)| reason.contains("Code Belt has run Prisma 6 only, and this project has prisma 7.0.0")),
        "{reply}"
    );
}

#[test]
fn a_drizzle_snapshot_beside_its_journal_is_migration_history_and_any_other_json_that_names_the_table_is_not() {
    let root = drizzle_project(Some(DRIZZLE_KIT));
    write(root.path(), "db/meta/_journal.json", "{\"entries\": []}\n");
    write(
        root.path(),
        "db/meta/0000_snapshot.json",
        "{\"tables\": {\"public.people\": {\"name\": \"people\"}}}\n",
    );
    let reply = ask(
        root.path(),
        &["can-delete", "db/0000.sql#people", "--json"],
        0,
    );
    assert_eq!(reply["kind"], "answered", "{reply}");
    write(
        root.path(),
        "config/tables.json",
        "{\"tables\": [\"people\"]}\n",
    );
    write(
        root.path(),
        "other/meta/0001_snapshot.json",
        "{\"tables\": [\"people\"]}\n",
    );
    let reply = ask(
        root.path(),
        &["can-delete", "db/0000.sql#people", "--json"],
        2,
    );
    let files: Vec<_> = gaps(&reply).into_iter().map(|(file, _)| file).collect();
    assert_eq!(
        files,
        ["config/tables.json", "other/meta/0001_snapshot.json"],
        "{reply}"
    );
}
