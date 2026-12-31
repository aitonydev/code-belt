use super::{Destination, Format, Kind, ParseFailure};
use super::{links, named};

const WILDCARD: Destination = Destination::UnresolvedColumn("the SQL projection wildcard does not name individual columns");

#[test]
fn sql_key() {
    let source = "-- dialect: postgresql\nCREATE TABLE people (id int PRIMARY KEY);\nCREATE TABLE visits (owner int, FOREIGN KEY (owner) REFERENCES people (id));\nCREATE INDEX people_id ON people (id);\nSELECT * FROM people;\n";
    let document = Format::SQL.parse(source).expect("PostgreSQL");
    assert_eq!(
        named(&document.items),
        [
            ("people", Kind::Table),
            ("visits", Kind::Table),
            ("people_id", Kind::Index)
        ]
    );
    assert_eq!(named(&document.items[1].members), [("owner", Kind::Column)]);
    let sites = document
        .links
        .iter()
        .map(|link| {
            (
                source[..link.at.start].lines().count(),
                &source[link.at.clone()],
                &link.target,
            )
        })
        .collect::<Vec<_>>();
    let people = Destination::Table(vec!["people".into()]);
    assert_eq!(
        sites,
        [
            (3, "people", &people),
            (4, "people", &people),
            (5, "*", &WILDCARD),
            (5, "people", &Destination::QueryTable(vec!["people".into()]))
        ]
    );
}

#[test]
fn sql_dialect_must_be_declared_and_supported() {
    assert_eq!(
        Format::SQL.parse("SELECT 1;").unwrap_err(),
        ParseFailure::UnknownSqlDialect(None)
    );
    assert_eq!(
        Format::SQL
            .parse("-- dialect: fictional\nSELECT 1;")
            .unwrap_err(),
        ParseFailure::UnknownSqlDialect(Some("fictional".into()))
    );
    assert!(
        Format::SQL
            .parse("-- dialect: postgresql\nSELECT 1;")
            .is_ok()
    );
}

#[test]
fn sql_does_not_confuse_a_quoted_dot_or_a_query_alias_with_a_table() {
    let source = "-- dialect: postgresql\nCREATE TABLE \"sales.people\" (id int);\nCREATE TABLE sales.people (id int);\nWITH people AS (SELECT * FROM people) SELECT * FROM people;\nSELECT * FROM \"sales.people\" JOIN sales.people AS p ON p.id=1;\n";
    let document = Format::SQL.parse(source).expect("PostgreSQL");
    assert_eq!(
        named(&document.items),
        [
            ("\"sales.people\"", Kind::Table),
            ("sales.people", Kind::Table)
        ]
    );
    assert_eq!(
        links(&document, source),
        [
            ("*", &WILDCARD),
            ("people", &Destination::Table(vec!["people".into()])),
            ("*", &WILDCARD),
            ("*", &WILDCARD),
            (
                "\"sales.people\"",
                &Destination::QueryTable(vec!["sales.people".into()])
            ),
            (
                "sales.people",
                &Destination::QueryTable(vec!["sales".into(), "people".into()])
            ),
            (
                "p.id",
                &Destination::Column { table: "sales.people".into(), name: "id".into() }
            ),
        ]
    );
}

#[test]
fn an_alter_table_column_that_references_a_table_is_a_foreign_key_use() {
    let source = "-- dialect: postgresql\nCREATE TABLE people (id int PRIMARY KEY);\nCREATE TABLE visits (id int);\nALTER TABLE visits ADD COLUMN owner int REFERENCES people (id);\n";
    let document = Format::SQL.parse(source).expect("PostgreSQL");
    let sites: Vec<(usize, &str)> = document
        .links
        .iter()
        .map(|link| {
            (
                source[..link.at.start].lines().count(),
                &source[link.at.clone()],
            )
        })
        .collect();
    assert_eq!(sites, [(4, "visits"), (4, "people")]);
}

#[test]
fn an_index_without_a_name_is_unread_and_declares_no_index() {
    let source = "-- dialect: postgresql\nCREATE TABLE people (id int);\nCREATE INDEX ON people (id);\n";
    let document = Format::SQL.parse(source).expect("PostgreSQL");
    assert!(
        named(&document.items)
            .iter()
            .all(|(_, kind)| *kind != Kind::Index)
    );
    let unread: Vec<&str> = document
        .unread
        .iter()
        .map(|unread| &source[unread.at.clone()])
        .collect();
    assert_eq!(unread, ["CREATE INDEX ON people (id)"]);
}
