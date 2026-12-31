use crate::syntax::formats::tests::{links, named};
use crate::syntax::formats::{Destination, Document, Format, Kind};

/// Reads a PostgreSQL source whose only table link names `people`, and returns its document.
fn reads_only_people(source: &str) -> Document {
    let document = Format::SQL.parse(source).expect("PostgreSQL");
    assert_eq!(
        links(&document, source),
        [("people", &Destination::Table(vec!["people".into()]))]
    );
    document
}

#[test]
fn sql_drop_and_truncate_name_the_table_they_remove() {
    let source =
        "-- dialect: postgresql\nDROP TABLE IF EXISTS orders;\nTRUNCATE TABLE audit_log, \"Audit\";\nDROP INDEX orders_idx;\n";
    let document = Format::SQL.parse(source).expect("PostgreSQL");
    assert_eq!(
        links(&document, source),
        [
            ("orders", &Destination::Table(vec!["orders".into()])),
            ("audit_log", &Destination::Table(vec!["audit_log".into()])),
            ("\"Audit\"", &Destination::Table(vec!["Audit".into()])),
        ]
    );
}

#[test]
fn sql_grant_revoke_comment_and_drop_view_name_their_tables() {
    let source = "-- dialect: postgresql\nGRANT SELECT ON people TO reader;\nREVOKE INSERT ON orders FROM writer;\nCOMMENT ON TABLE people IS 'x';\nDROP VIEW old_view;\n";
    let document = Format::SQL.parse(source).expect("PostgreSQL");
    assert_eq!(
        links(&document, source),
        [
            ("people", &Destination::Table(vec!["people".into()])),
            ("orders", &Destination::Table(vec!["orders".into()])),
            ("people", &Destination::Table(vec!["people".into()])),
            ("old_view", &Destination::Table(vec!["old_view".into()])),
        ]
    );
    assert_eq!(document.unread, []);
}

#[test]
fn sql_comment_on_a_column_names_its_table_not_the_column() {
    let source = "-- dialect: postgresql\nCOMMENT ON COLUMN s.t.c IS 'x';\n";
    let document = Format::SQL.parse(source).expect("PostgreSQL");
    assert_eq!(
        links(&document, source),
        [("s.t", &Destination::Table(vec!["s".into(), "t".into()]))]
    );
    assert_eq!(document.unread, []);
}

#[test]
fn sql_a_grant_on_every_table_of_a_schema_is_unread() {
    let source = "-- dialect: postgresql\nGRANT SELECT ON ALL TABLES IN SCHEMA public TO reader;\n";
    let document = Format::SQL.parse(source).expect("PostgreSQL");
    assert_eq!(links(&document, source), []);
    let [unread] = document.unread.as_slice() else {
        panic!("{document:?}")
    };
    assert_eq!(&source[unread.at.clone()], "public");
    assert!(unread.reason.starts_with("GRANT or REVOKE on every table"));
}

#[test]
fn sql_a_trigger_reads_the_table_it_fires_on_and_not_its_routine() {
    let source = "-- dialect: postgresql\nCREATE TABLE people (id int);\nCREATE TRIGGER audit AFTER INSERT ON people FOR EACH ROW EXECUTE FUNCTION f();\n";
    let document = reads_only_people(source);
    assert_eq!(document.unread, []);
}

#[test]
fn sql_drop_trigger_preserves_later_declaration_extents() {
    let source =
        "-- dialect: postgresql\nDROP TRIGGER IF EXISTS \"café; audit\"\n  ON people CASCADE; CREATE TABLE people (id int);\n";
    let document = reads_only_people(source);
    assert_eq!(named(&document.items), [("people", Kind::Table)]);
    assert_eq!(
        &source[document.items[0].extent.clone()],
        "CREATE TABLE people (id int)"
    );
    assert_eq!(document.unread, []);
}

#[test]
fn sql_a_renamed_table_name_that_the_reader_does_not_read_is_unread_not_silent() {
    let source = "-- dialect: postgresql\nCREATE TABLE people (id int);\nALTER TABLE people RENAME TO staff;\n";
    let document = reads_only_people(source);
    let [unread] = document.unread.as_slice() else {
        panic!("{document:?}")
    };
    assert_eq!(&source[unread.at.clone()], "staff");
    assert_eq!(
        unread.reason,
        "RENAME TO names this object, which Code Belt does not read here"
    );
}

const DRIZZLE_BLOCK: &str = "DO $$ BEGIN\n ALTER TABLE t ADD CONSTRAINT f FOREIGN KEY (u) REFERENCES \"public\".users(id);\nEXCEPTION\n WHEN duplicate_object THEN null;\nEND $$;";

fn unread_reasons(source: &str) -> Vec<(String, String)> {
    let document = Format::SQL.parse(source).expect("PostgreSQL");
    document
        .unread
        .iter()
        .map(|unread| (source[unread.at.clone()].to_owned(), unread.reason.clone()))
        .collect()
}

#[test]
fn sql_a_do_block_of_one_statement_and_an_idle_handler_is_read_at_its_own_bytes() {
    let source = format!("-- dialect: postgresql\n{DRIZZLE_BLOCK}\nCREATE TABLE t (id serial PRIMARY KEY, u integer);\n");
    let document = Format::SQL.parse(&source).expect("PostgreSQL");
    assert_eq!(named(&document.items), [("t", Kind::Table)]);
    assert_eq!(
        named(&document.items[0].members),
        [("id", Kind::Column), ("u", Kind::Column)]
    );
    assert_eq!(
        links(&document, &source),
        [
            ("t", &Destination::Table(vec!["t".into()])),
            (
                "\"public\".users",
                &Destination::Table(vec!["public".into(), "users".into()])
            ),
        ]
    );
    assert_eq!(document.unread, []);
}

#[test]
fn sql_every_statement_of_a_do_block_is_read_and_a_handler_naming_no_work_is_not_a_gap() {
    let source = "-- dialect: postgresql\nDO $$ BEGIN\n ALTER TABLE a ADD COLUMN x int;\n ALTER TABLE b ADD COLUMN y int;\nEXCEPTION WHEN duplicate_column THEN NULL; WHEN undefined_table THEN NULL;\nEND $$;\n";
    let document = Format::SQL.parse(source).expect("PostgreSQL");
    assert_eq!(
        links(&document, source),
        [
            ("a", &Destination::Table(vec!["a".into()])),
            ("b", &Destination::Table(vec!["b".into()])),
        ]
    );
    assert_eq!(document.unread, []);
}

#[test]
fn sql_a_do_block_with_a_handler_that_does_work_is_unread_whole() {
    let block = "DO $$ BEGIN\n ALTER TABLE a ADD COLUMN x int;\nEXCEPTION WHEN OTHERS THEN RAISE NOTICE 'no';\nEND $$";
    let source = format!("-- dialect: postgresql\n{block};\n");
    assert_eq!(
        unread_reasons(&source),
        [(
            block.to_owned(),
            "sqlparser 0.64.0 does not read this statement".to_owned()
        )]
    );
    let document = Format::SQL.parse(&source).expect("PostgreSQL");
    assert_eq!(links(&document, &source), []);
}

#[test]
fn sql_a_do_block_with_a_branch_or_a_declaration_is_unread_whole() {
    for block in [
        "DO $$ BEGIN IF true THEN ALTER TABLE a ADD COLUMN x int; END IF; END $$",
        "DO $$ DECLARE n int; BEGIN ALTER TABLE a ADD COLUMN x int; END $$",
        "DO $$ BEGIN ALTER TABLE a ADD COLUMN x int; PERFORM 1; END $$",
        "DO $$ BEGIN END $$",
    ] {
        let source = format!("-- dialect: postgresql\n{block};\nCREATE TABLE t (id int);\n");
        assert_eq!(
            unread_reasons(&source),
            [(
                block.to_owned(),
                "sqlparser 0.64.0 does not read this statement".to_owned()
            )],
            "{block}"
        );
        let document = Format::SQL.parse(&source).expect("PostgreSQL");
        assert_eq!(named(&document.items), [("t", Kind::Table)], "{block}");
    }
}

#[test]
fn sql_a_table_the_syntax_tree_misreads_takes_its_extent_from_sqlparser() {
    let table = "CREATE TABLE \"teams\" (\n\t\"id\" serial PRIMARY KEY NOT NULL,\n\t\"created_at\" timestamp DEFAULT now() NOT NULL,\n\tCONSTRAINT \"teams_name_unique\" UNIQUE(\"id\")\n);";
    let source = format!("-- dialect: postgresql\n{table}\n");
    let document = Format::SQL.parse(&source).expect("PostgreSQL");
    let [teams] = document.items.as_slice() else {
        panic!("one table, not {:?}", document.items);
    };
    assert_eq!(teams.name, "teams");
    assert_eq!(&source[teams.extent.clone()], table.trim_end_matches(';'));
    assert_eq!(
        named(&teams.members),
        [("id", Kind::Column), ("created_at", Kind::Column)]
    );
    assert_eq!(
        &source[teams.members[1].extent.clone()],
        "\"created_at\" timestamp DEFAULT now() NOT NULL"
    );
    assert_eq!(document.unread, []);
}

#[test]
fn a_utf8_byte_order_mark_does_not_hide_the_first_statement() {
    let body = "-- dialect: postgresql\nCREATE TABLE people (id int);\nCREATE TABLE pets (id int);\n";
    let source = format!("\u{feff}{body}");
    let document = Format::SQL.parse(&source).expect("PostgreSQL");
    assert_eq!(
        named(&document.items),
        [("people", Kind::Table), ("pets", Kind::Table)]
    );
    assert_eq!(document.unread, []);
    let people = &document.items[0];
    assert_eq!(
        &source[people.at.clone()],
        "people",
        "places stay the bytes of the file"
    );
}

#[test]
fn a_byte_order_mark_before_a_statement_without_a_dialect_line_still_reads_it() {
    let source = "\u{feff}CREATE TABLE people (id int);\n";
    let document = Format::SQL
        .parse_in(source, Some(crate::syntax::formats::SqlDialect::Postgres))
        .expect("PostgreSQL");
    assert_eq!(named(&document.items), [("people", Kind::Table)]);
    assert_eq!(document.unread, []);
}
