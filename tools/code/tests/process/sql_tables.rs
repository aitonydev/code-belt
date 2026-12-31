//! Table references of SQL files, read through the built executable. `refs` answers the places that
//! name a declared table; `uses` answers the places of a file, with the gaps of the names it cannot
//! resolve. A statement that names a table and is not read must leave a gap, never a complete answer.

use std::collections::BTreeSet;

use serde_json::Value;

use crate::asking::{code, list, place, text};

const SOURCE: &str = include_str!("../fixtures/sql-tables/tables.sql");
const KEY: &str = include_str!("../fixtures/sql-tables/tables.key.json");

const NOT_DECLARED: &str = "the workspace does not have exactly one declaration of this name";
const RENAME: &str = "RENAME TO names this object, which Code Belt does not read here";
const SCHEMA_WIDE: &str =
    "GRANT or REVOKE on every table or view of a schema names no single table, and Code Belt cannot list them";

fn workspace(source: &str) -> tempfile::TempDir {
    let root = tempfile::tempdir().expect("SQL table workspace");
    std::fs::write(root.path().join("tables.sql"), source).expect("SQL table source");
    root
}

/// The exit status and the one outcome that the executable printed.
fn outcome(root: &std::path::Path, arguments: &[&str]) -> (Option<i32>, Value) {
    let output = code(root, arguments);
    let reply = serde_json::from_slice::<Value>(&output.stdout);
    assert!(reply.is_ok(), "{arguments:?}: {reply:?} {output:?}");
    (output.status.code(), reply.expect("checked above"))
}

fn places(sites: &Value, field: &str) -> BTreeSet<String> {
    list(sites).iter().map(|site| place(&site[field])).collect()
}

fn gap_reasons(reply: &Value) -> Vec<String> {
    list(&reply["coverage"]["gaps"])
        .iter()
        .map(|gap| text(&gap["reason"]).to_owned())
        .collect()
}

fn gap_files(reply: &Value) -> Vec<String> {
    list(&reply["coverage"]["gaps"])
        .iter()
        .map(|gap| text(&gap["file"]).to_owned())
        .collect()
}

fn gap_lines(reply: &Value) -> Vec<Option<u64>> {
    list(&reply["coverage"]["gaps"])
        .iter()
        .map(|gap| gap["at"][0]["line"].as_u64())
        .collect()
}

#[test]
fn qualified_sql_misses_have_typed_targets_and_keep_valid_neighbors() {
    let root = workspace(concat!(
        "-- dialect: postgresql\n",
        "CREATE TABLE people (id int);\n",
        "SELECT p.missing_id, p.id FROM people AS p;\n",
        "SELECT 1 FROM missing_people;\n",
    ));
    let (status, reply) = outcome(root.path(), &["uses", "tables.sql", "--json"]);
    assert_eq!(status, Some(2), "{reply}");
    let targets: Vec<_> = list(&reply["coverage"]["gaps"])
        .iter()
        .map(|gap| &gap["missingTarget"])
        .collect();
    assert_eq!(
        targets,
        [
            &serde_json::json!({"kind":"sql_column","file":"tables.sql","table":"people","name":"missing_id"}),
            &serde_json::json!({"kind":"sql_table","file":"tables.sql","name":"missing_people"}),
        ],
        "{reply}"
    );
    assert_eq!(
        places(&reply["value"]["formatReferences"], "from"),
        BTreeSet::from(["tables.sql:3:22".to_owned(), "tables.sql:3:32".to_owned(),])
    );
}

#[test]
fn sql_uncertainty_does_not_become_a_typed_missing_target() {
    let root = workspace(concat!(
        "-- dialect: postgresql\n",
        "CREATE TABLE people AS SELECT 1 AS id;\n",
        "SELECT p.missing_id FROM people AS p;\n",
        "WITH local AS (SELECT 1) SELECT 1 FROM local;\n",
        "SELECT 1 FROM external_table;\n",
    ));
    std::fs::write(
        root.path().join("other.sql"),
        "-- dialect: oracle\nCREATE TABLE external_table (id int);\n",
    )
    .expect("unsupported schema");
    let (status, reply) = outcome(root.path(), &["uses", "tables.sql", "--json"]);
    assert_eq!(status, Some(2), "{reply}");
    let gaps = list(&reply["coverage"]["gaps"]);
    assert!(
        gaps.iter().any(|gap| gap["kind"] == "unknown_sql_dialect"),
        "{reply}"
    );
    assert!(
        gaps.iter().all(|gap| gap.get("missingTarget").is_none()),
        "{reply}"
    );
    assert!(gaps.iter().any(|gap| gap["at"][0]["line"] == 5), "{reply}");
}

/// The column where the first gap of an answer starts.
fn first_gap_column(reply: &Value) -> &Value {
    &list(&reply["coverage"]["gaps"])[0]["at"][0]["column"]
}

/// The answer of `refs` for the table `people` of a source, which must be incomplete with status 2.
fn incomplete_refs_of_people(source: &str) -> Value {
    let root = workspace(source);
    let (status, reply) = outcome(root.path(), &["refs", "tables.sql#people", "--json"]);
    assert_eq!(reply["kind"], "incomplete", "{reply}");
    assert_eq!(status, Some(2), "{reply}");
    reply
}

#[test]
fn refs_name_every_table_reference_of_the_hand_written_key() {
    let key: Value = serde_json::from_str(KEY).expect("SQL table key");
    let root = workspace(SOURCE);
    let tables = key["tables"].as_object().expect("keyed tables");
    let mut checked = 0;
    for (name, table) in tables {
        if table.get("declared").is_none() {
            continue;
        }
        checked += 1;
        let target = format!("tables.sql#{name}");
        let (status, reply) = outcome(root.path(), &["refs", &target, "--json"]);
        assert_eq!(reply["kind"], "answered", "{target}: {reply}");
        assert_eq!(status, Some(0), "{target}: {reply}");
        let expected = list(&table["references"])
            .iter()
            .map(|site| text(site).to_owned())
            .collect::<BTreeSet<_>>();
        assert_eq!(
            places(&reply["value"]["formatReferences"], "from"),
            expected,
            "{target}"
        );
    }
    assert_eq!(checked, 2, "the key declares two tables");
}

#[test]
fn uses_name_the_declared_tables_and_gap_the_names_it_cannot_resolve() {
    let key: Value = serde_json::from_str(KEY).expect("SQL table key");
    let root = workspace(SOURCE);
    let (status, reply) = outcome(root.path(), &["uses", "tables.sql", "--json"]);
    assert_eq!(reply["kind"], "incomplete", "{reply}");
    assert_eq!(status, Some(2), "{reply}");
    let mut expected = BTreeSet::new();
    for table in key["tables"].as_object().expect("keyed tables").values() {
        if table.get("declared").is_some() {
            expected.extend(
                list(&table["references"])
                    .iter()
                    .map(|site| text(site).to_owned()),
            );
        }
    }
    assert_eq!(
        places(&reply["value"]["formatReferences"], "from"),
        expected
    );
    let gaps = list(&reply["coverage"]["gaps"]);
    assert_eq!(
        gaps.iter()
            .map(|gap| text(&gap["reason"]))
            .collect::<Vec<_>>(),
        [NOT_DECLARED, NOT_DECLARED]
    );
    let sites = gaps
        .iter()
        .map(|gap| format!("{}:{}", gap["at"][0]["line"], gap["at"][0]["column"]))
        .collect::<Vec<_>>();
    assert_eq!(sites, ["12:22", "13:11"]);
}

#[test]
fn a_trigger_is_a_reference_to_the_table_it_fires_on() {
    let root = workspace(
        "-- dialect: postgresql\nCREATE TABLE people (id int);\nCREATE TRIGGER audit AFTER INSERT ON people FOR EACH ROW EXECUTE FUNCTION f();\n",
    );
    let (status, reply) = outcome(root.path(), &["refs", "tables.sql#people", "--json"]);
    assert_eq!(reply["kind"], "answered", "{reply}");
    assert_eq!(status, Some(0), "{reply}");
    assert_eq!(
        places(&reply["value"]["formatReferences"], "from"),
        BTreeSet::from(["tables.sql:3:38".to_owned()])
    );
}

#[test]
fn a_renamed_table_name_that_the_reader_does_not_read_is_a_gap_not_a_complete_answer() {
    let reply = incomplete_refs_of_people(
        "-- dialect: postgresql\nCREATE TABLE people (id int);\nALTER TABLE people RENAME TO staff;\n",
    );
    assert_eq!(gap_reasons(&reply), [RENAME]);
    assert_eq!(
        places(&reply["value"]["formatReferences"], "from"),
        BTreeSet::from(["tables.sql:3:13".to_owned()])
    );
    assert_eq!(first_gap_column(&reply), 30, "{reply}");
}

#[test]
fn a_grant_on_every_table_of_a_schema_is_a_gap_not_a_silent_answer() {
    let reply = incomplete_refs_of_people(
        "-- dialect: postgresql\nCREATE TABLE people (id int);\nGRANT SELECT ON ALL TABLES IN SCHEMA public TO reader;\n",
    );
    assert_eq!(gap_reasons(&reply), [SCHEMA_WIDE]);
    assert_eq!(first_gap_column(&reply), 38, "{reply}");
}

#[test]
fn sql_column_refs_use_the_declaration_before_and_after_its_rename() {
    let root = workspace(concat!(
        "-- dialect: postgresql\n",
        "CREATE TABLE sales.people (\"Person.Id\" int, keep int);\n",
        "SELECT p.\"Person.Id\" FROM sales.people AS p;\n",
        "ALTER TABLE sales.people RENAME COLUMN \"Person.Id\" TO renamed;\n",
        "SELECT sales.people.renamed FROM sales.people;\n",
    ));
    let target = serde_json::json!({
        "kind": "sql_column", "file": "tables.sql", "table": "sales.people", "name": "Person.Id"
    });
    for args in [
        ["refs", "tables.sql#sales%2Epeople.Person%2EId", "--json"],
        ["uses", "tables.sql", "--json"],
    ] {
        let (status, reply) = outcome(root.path(), &args);
        assert_eq!(status, Some(0), "{reply}");
        let sites: Vec<_> = list(&reply["value"]["formatReferences"])
            .iter()
            .filter(|edge| edge["to"]["kind"] == "sql_column")
            .map(|edge| {
                (
                    place(&edge["from"]),
                    edge["from"]["end"]["column"].as_u64(),
                    &edge["to"],
                )
            })
            .collect();
        assert_eq!(
            sites,
            [
                ("tables.sql:3:8".into(), Some(21), &target),
                ("tables.sql:5:8".into(), Some(28), &target)
            ],
        );
    }
}

#[test]
fn sql_column_gaps_keep_the_valid_neighbor_and_bind_to_statement_order() {
    let root = workspace(concat!(
        "-- dialect: postgresql\n",
        "SELECT a.keep FROM sales.people AS a;\n",
        "CREATE TABLE sales.people (id int, keep int);\n",
        "CREATE TABLE archive.people (id int);\n",
        "SELECT people.id, id, sales.people.keep FROM sales.people JOIN archive.people ON true;\n",
        "ALTER TABLE sales.people DROP COLUMN id;\n",
        "SELECT p.id, p.keep FROM sales.people AS p;\n",
        "DROP TABLE sales.people;\n",
        "SELECT p.keep FROM sales.people AS p;\n",
    ));
    let (status, reply) = outcome(root.path(), &["uses", "tables.sql", "--json"]);
    assert_eq!(status, Some(2), "{reply}");
    let gaps = gap_reasons(&reply);
    assert!(
        gaps.iter()
            .any(|gap| gap == "the SQL column qualifier names multiple visible tables"),
        "{reply}"
    );
    assert!(
        gaps.iter()
            .any(|gap| gap == "the SQL column is unqualified"),
        "{reply}"
    );
    assert!(
        gaps.iter()
            .any(|gap| gap == "the qualified SQL column is absent at this statement in the migration"),
        "{reply}"
    );
    let sites = list(&reply["value"]["formatReferences"])
        .iter()
        .filter(|edge| edge["to"]["kind"] == "sql_column")
        .map(|site| place(&site["from"]))
        .collect::<Vec<_>>();
    assert_eq!(sites, ["tables.sql:5:23", "tables.sql:7:14"], "{reply}");
}

#[test]
fn recreated_sql_columns_are_gaps_when_the_target_cannot_distinguish_them() {
    let root = workspace(concat!(
        "-- dialect: postgresql\n",
        "CREATE TABLE people (id int, retained int);\n",
        "SELECT p.id, p.retained FROM people AS p;\n",
        "DROP TABLE people;\n",
        "CREATE TABLE people (id text);\n",
        "SELECT p.id FROM people AS p;\n",
    ));

    for declaration in ["2", "5"] {
        let (status, reply) = outcome(
            root.path(),
            &[
                "refs",
                "tables.sql#people.id",
                "--line",
                declaration,
                "--json",
            ],
        );
        assert_eq!(status, Some(2), "{reply}");
        assert!(
            list(&reply["value"]["formatReferences"]).is_empty(),
            "{reply}"
        );
        assert_eq!(gap_lines(&reply), [Some(3), Some(6)], "{reply}");
    }

    let (status, reply) = outcome(root.path(), &["uses", "tables.sql", "--json"]);
    assert_eq!(status, Some(2), "{reply}");
    let columns: Vec<_> = list(&reply["value"]["formatReferences"])
        .iter()
        .filter(|edge| edge["to"]["kind"] == "sql_column")
        .map(|edge| text(&edge["to"]["name"]))
        .collect();
    assert_eq!(columns, ["retained"], "{reply}");
}

#[test]
fn projection_wildcards_leave_column_gaps_but_count_star_does_not() {
    let root = workspace(concat!(
        "-- dialect: postgresql\n",
        "CREATE TABLE people (id int, retained int);\n",
        "SELECT p.* FROM people AS p;\n",
        "SELECT * FROM people AS p;\n",
        "SELECT count(*) FROM people AS p;\n",
        "SELECT p.id FROM people AS p;\n",
    ));
    let (status, reply) = outcome(root.path(), &["refs", "tables.sql#people.id", "--json"]);
    assert_eq!(status, Some(2), "{reply}");
    assert_eq!(gap_lines(&reply), [Some(3), Some(4)], "{reply}");
    assert_eq!(
        places(&reply["value"]["formatReferences"], "from"),
        BTreeSet::from(["tables.sql:6:8".to_owned()]),
        "{reply}"
    );
}

#[test]
fn can_delete_of_a_table_is_never_a_yes_while_application_code_names_it() {
    let root = workspace("-- dialect: postgresql\nCREATE TABLE people (id int);\n");
    let (status, reply) = outcome(root.path(), &["can-delete", "tables.sql#people", "--json"]);
    assert_eq!(status, Some(0), "{reply}");
    assert_eq!(reply["kind"], "answered", "{reply}");
    std::fs::write(
        root.path().join("repo.ts"),
        "export const q = db.execute(\"select * from people\");\n",
    )
    .expect("a query");
    let (status, reply) = outcome(root.path(), &["can-delete", "tables.sql#people", "--json"]);
    assert_eq!(status, Some(2), "{reply}");
    assert_eq!(reply["kind"], "incomplete", "{reply}");
    let files: Vec<_> = list(&reply["coverage"]["gaps"])
        .iter()
        .map(|gap| text(&gap["file"]).to_owned())
        .collect();
    assert_eq!(files, ["repo.ts"], "{reply}");
}

#[test]
fn a_table_that_an_orm_schema_declares_is_a_reference_so_it_cannot_be_deleted_and_refs_lists_it() {
    let root = workspace("-- dialect: postgresql\nCREATE TABLE people (id int);\n");
    std::fs::write(
        root.path().join("schema.ts"),
        "export const people = pgTable(\"people\", {});\n",
    )
    .expect("an ORM schema");
    for operation in ["refs", "can-delete"] {
        let (status, reply) = outcome(root.path(), &[operation, "tables.sql#people", "--json"]);
        assert_eq!(reply["kind"], "answered", "{operation}: {reply}");
        let sites = places(&reply["value"]["formatReferences"], "from");
        assert_eq!(
            sites,
            BTreeSet::from(["schema.ts:1:31".to_owned()]),
            "{operation}: {reply}"
        );
        let origin = &reply["value"]["formatReferences"][0]["origin"];
        assert_eq!(origin["program"]["name"], "oxc", "{operation}: {reply}");
        assert_eq!(
            status,
            Some(i32::from(operation == "can-delete")),
            "{operation}: {reply}"
        );
    }
}

#[test]
fn refs_of_a_table_gaps_a_typescript_sql_template_that_names_it() {
    let root = workspace("-- dialect: postgresql\nCREATE TABLE people (id int);\n");
    std::fs::write(
        root.path().join("repo.ts"),
        "export const q = sql`select * from people`;\n",
    )
    .expect("a template");
    let (status, reply) = outcome(root.path(), &["refs", "tables.sql#people", "--json"]);
    assert_eq!(status, Some(2), "{reply}");
    assert_eq!(reply["kind"], "incomplete", "{reply}");
    assert_eq!(gap_files(&reply), ["repo.ts"], "{reply}");
}

#[test]
fn can_delete_many_judges_a_sql_table_the_same_way() {
    let root = workspace("-- dialect: postgresql\nCREATE TABLE people (id int);\n");
    std::fs::write(
        root.path().join("repo.py"),
        "cur.execute('select * from people')\n",
    )
    .expect("a query");
    let (status, reply) = outcome(
        root.path(),
        &["can-delete-many", "tables.sql#people", "--json"],
    );
    assert_eq!(status, Some(2), "{reply}");
    let entries = list(&reply["value"]["entries"]);
    assert_eq!(entries.len(), 1, "{reply}");
    assert_eq!(entries[0]["outcome"]["kind"], "incomplete", "{reply}");
    assert!(reply.to_string().contains("repo.py"), "{reply}");
}

fn can_delete_status(source: &str, selector: &str) -> (Option<i32>, Value) {
    let root = workspace(source);
    outcome(root.path(), &["can-delete", selector, "--json"])
}

#[test]
fn can_delete_of_a_table_is_incomplete_when_a_statement_names_it_where_no_reader_matches_it() {
    let uses = [
        "VACUUM people;",
        "CREATE TABLE child () INHERITS (people);",
        "CREATE SEQUENCE s OWNED BY people.id;",
        "ALTER TABLE other ATTACH PARTITION people FOR VALUES FROM (1) TO (2);",
        "CREATE FUNCTION f() RETURNS int LANGUAGE sql AS $fn$ SELECT count(*) FROM people $fn$;",
        "CREATE FUNCTION f() RETURNS int LANGUAGE sql AS 'SELECT count(*) FROM people';",
    ];
    for statement in uses {
        let source =
            format!("-- dialect: postgresql\nCREATE TABLE people (id int);\nCREATE TABLE other (id int);\n{statement}\n");
        let (status, reply) = can_delete_status(&source, "tables.sql#people");
        assert_eq!(status, Some(2), "{statement}: {reply}");
        assert_eq!(reply["kind"], "incomplete", "{statement}: {reply}");
    }
}

#[test]
fn a_qualifier_of_a_table_that_a_statement_also_reads_is_not_a_gap() {
    let (status, reply) = can_delete_status(
        "-- dialect: postgresql\nCREATE TABLE people (id int);\nSELECT people.id FROM people;\n",
        "tables.sql#people",
    );
    assert_eq!(reply["kind"], "answered", "{reply}");
    assert_ne!(status, Some(2), "{reply}");
}

#[test]
fn can_delete_of_a_column_is_incomplete_when_a_statement_about_its_table_names_it() {
    let uses = [
        "CREATE INDEX people_email ON people (email);",
        "ALTER TABLE people ADD CONSTRAINT u UNIQUE (email);",
        "ALTER TABLE other ADD FOREIGN KEY (id) REFERENCES people (email);",
        "INSERT INTO people (email) VALUES ('a');",
        "CREATE POLICY p ON people USING (email > '');",
        "CREATE VIEW v AS SELECT email FROM people;",
        "ALTER TABLE people ALTER COLUMN email TYPE text;",
        "COMMENT ON COLUMN people.email IS 'x';",
    ];
    for statement in uses {
        let source = format!(
            "-- dialect: postgresql\nCREATE TABLE people (id int, email text);\nCREATE TABLE other (id int);\n{statement}\n"
        );
        let (status, reply) = can_delete_status(&source, "tables.sql#people.email");
        assert_eq!(status, Some(2), "{statement}: {reply}");
        assert_eq!(reply["kind"], "incomplete", "{statement}: {reply}");
    }
}

#[test]
fn a_column_that_no_statement_names_is_still_a_yes() {
    let (status, reply) = can_delete_status(
        "-- dialect: postgresql\nCREATE TABLE people (id int, email text);\nINSERT INTO people (id) VALUES (1);\n",
        "tables.sql#people.email",
    );
    assert_eq!(reply["kind"], "answered", "{reply}");
    assert_ne!(status, Some(2), "{reply}");
}

#[test]
fn a_table_named_in_another_schema_than_its_declaration_is_a_gap_not_a_missing_reference() {
    let cases = [
        (
            "SET search_path TO app;\nCREATE TABLE people (id int);\nALTER TABLE app.people ADD COLUMN x int;\n",
            "people",
        ),
        (
            "CREATE TABLE app.people (id int);\nSET search_path TO app;\nALTER TABLE people ADD COLUMN x int;\n",
            "app%2Epeople",
        ),
    ];
    for (body, name) in cases {
        let source = format!("-- dialect: postgresql\n{body}");
        let (status, reply) = can_delete_status(&source, &format!("tables.sql#{name}"));
        assert_eq!(status, Some(2), "{body}: {reply}");
    }
}

#[test]
fn a_configuration_or_data_file_that_holds_the_table_name_is_a_consumer_gap() {
    for (file, text) in [
        (
            "metadata/tables.yaml",
            "- table:\n    name: people\n    schema: public\n",
        ),
        ("sources.yml", "sources:\n  - tables: [people]\n"),
        ("connector.toml", "include = \"public.people\"\n"),
        (
            "connector.json",
            "{\"table.include.list\": \"public.people\"}\n",
        ),
    ] {
        let root = workspace("-- dialect: postgresql\nCREATE TABLE people (id int);\n");
        let path = root.path().join(file);
        std::fs::create_dir_all(path.parent().expect("a folder")).expect("a folder");
        std::fs::write(&path, text).expect("a configuration file");
        let (status, reply) = outcome(root.path(), &["can-delete", "tables.sql#people", "--json"]);
        assert_eq!(status, Some(2), "{file}: {reply}");
        assert!(reply.to_string().contains(file), "{file}: {reply}");
    }
}

#[test]
fn a_package_manifest_that_holds_the_name_is_not_a_consumer() {
    let root = workspace("-- dialect: postgresql\nCREATE TABLE people (id int);\n");
    std::fs::write(
        root.path().join("package.json"),
        "{\"description\": \"people\"}\n",
    )
    .expect("a manifest");
    let (_, reply) = outcome(root.path(), &["can-delete", "tables.sql#people", "--json"]);
    assert_eq!(reply["kind"], "answered", "{reply}");
}

#[test]
fn a_case_insensitive_dialect_matches_a_quoted_mixed_case_table_to_a_lower_case_string() {
    for (dialect, status) in [
        ("sqlite", Some(2)),
        ("mysql", Some(2)),
        ("postgresql", Some(0)),
    ] {
        let root = workspace("CREATE TABLE \"People\" (id int);\n");
        std::fs::write(
            root.path().join(".sqlfluff"),
            format!("[sqlfluff]\ndialect = {dialect}\n"),
        )
        .expect("a project configuration");
        std::fs::write(
            root.path().join("repo.ts"),
            "export const q = db.prepare(\"select * from people\");\n",
        )
        .expect("a query");
        let (found, reply) = outcome(root.path(), &["can-delete", "tables.sql#People", "--json"]);
        assert_eq!(found, status, "{dialect}: {reply}");
    }
}

#[test]
fn a_column_that_only_a_function_body_names_is_not_a_yes() {
    let source = concat!(
        "-- dialect: postgresql\n",
        "CREATE TABLE people (id int, updated_at timestamp, name text);\n",
        "CREATE FUNCTION touch() RETURNS trigger LANGUAGE plpgsql AS $fn$ BEGIN INSERT INTO log VALUES (NEW.updated_at); RETURN NEW; END; $fn$;\n",
    );
    let (status, reply) = can_delete_status(source, "tables.sql#people.updated_at");
    assert_eq!(status, Some(2), "{reply}");
    let (status, reply) = can_delete_status(source, "tables.sql#people.name");
    assert_ne!(status, Some(2), "{reply}");
}

#[test]
fn a_table_rename_writes_its_declaration_and_every_reference_and_refuses_a_taken_name() {
    let root = workspace(concat!(
        "-- dialect: postgresql\n",
        "CREATE TABLE \"Note\" (\"id\" uuid PRIMARY KEY);\n",
        "CREATE TABLE \"Tag\" (\"noteId\" uuid NOT NULL REFERENCES \"Note\"(\"id\"));\n",
    ));
    let (status, taken) = outcome(
        root.path(),
        &[
            "change",
            "rename",
            "tables.sql#Note",
            "Tag",
            "--apply",
            "--json",
        ],
    );
    assert_eq!(
        (status, &taken["kind"]),
        (Some(3), &Value::from("refused")),
        "{taken}"
    );
    let (status, done) = outcome(
        root.path(),
        &[
            "change",
            "rename",
            "tables.sql#Note",
            "Memo",
            "--apply",
            "--json",
        ],
    );
    assert_eq!(
        (status, &done["kind"]),
        (Some(0), &Value::from("answered")),
        "{done}"
    );
    assert_eq!(
        std::fs::read_to_string(root.path().join("tables.sql")).expect("the renamed source"),
        concat!(
            "-- dialect: postgresql\n",
            "CREATE TABLE \"Memo\" (\"id\" uuid PRIMARY KEY);\n",
            "CREATE TABLE \"Tag\" (\"noteId\" uuid NOT NULL REFERENCES \"Memo\"(\"id\"));\n",
        )
    );
}

#[test]
fn unused_lists_a_table_that_nothing_names_and_leaves_out_a_referenced_one() {
    let root = workspace(concat!(
        "-- dialect: postgresql\n",
        "CREATE TABLE \"Note\" (\"id\" uuid PRIMARY KEY);\n",
        "CREATE TABLE \"Tag\" (\"noteId\" uuid NOT NULL REFERENCES \"Note\"(\"id\"));\n",
    ));
    let (status, found) = outcome(root.path(), &["unused", "tables.sql", "--json"]);
    assert_eq!(status, Some(0), "{found}");
    let names: Vec<String> = list(&found["value"]["unused"])
        .iter()
        .map(|unused| text(&unused["name"][0]).to_owned())
        .collect();
    assert_eq!(names, ["Tag"], "{found}");
}

#[test]
fn a_name_search_is_complete_beside_sql_that_does_not_spell_the_name() {
    let root = workspace("CREATE TABLE pets (id int);\n");
    std::fs::write(root.path().join("Pet.java"), "public class Pet {}\n").expect("a class");
    let (status, reply) = outcome(root.path(), &["find", "Pet", "--json"]);
    assert_eq!(status, Some(0), "{reply}");

    let (status, reply) = outcome(root.path(), &["find", "pets", "--json"]);
    assert_eq!(
        status,
        Some(2),
        "SQL without a dialect may declare it: {reply}"
    );
}
