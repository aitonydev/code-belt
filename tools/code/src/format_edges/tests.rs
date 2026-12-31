use std::path::Path;

use code_contract::{FileTarget, WorkspacePath};

use crate::syntax::formats::Format;

use super::catalog::{Catalog, File};
use super::domain::Domain;

fn sql() -> Format {
    Format::of(Path::new("any.sql")).expect("SQL")
}

fn catalog(sources: &[(&str, Format, &str)]) -> Catalog<'static> {
    let ready = sources
        .iter()
        .map(|(path, format, source)| {
            let file = WorkspacePath::parse(path).expect("a path");
            let document = format.parse(source).expect("format source");
            (
                file,
                File { source: (*source).to_owned(), document: document.into() },
            )
        })
        .collect();
    let mut catalog = Catalog::new(Path::new("."));
    catalog.ready = ready;
    catalog
}

#[test]
fn incoming_links_select_one_anchor_and_keep_their_source_grammar() {
    let catalog = catalog(&[
        (
            "index.html",
            Format::HTML,
            r#"<a href="guide.md#install">install</a>"#,
        ),
        (
            "guide.md",
            Format::MARKDOWN,
            "# Install\n\n[x](#install)\n\n# Test\n",
        ),
    ]);
    let file = WorkspacePath::parse("guide.md").expect("a path");
    let target = catalog.anchor(&file, "install").expect("one named anchor");
    let Ok((found, gaps)) = catalog.incoming(&target, Domain::Document, &|| false) else {
        panic!("look up incoming links");
    };
    let sites = found
        .iter()
        .map(|edge| (edge.from.to_string(), edge.origin.program.name.as_str()))
        .collect::<Vec<_>>();
    assert_eq!(
        sites,
        [
            ("guide.md:3:5".to_owned(), "tree-sitter-md"),
            ("index.html:1:10".to_owned(), "tree-sitter-html"),
        ]
    );
    assert_eq!(gaps, []);
}

#[test]
fn a_use_of_a_property_that_two_stylesheets_declare_reads_both() {
    let catalog = catalog(&[
        (
            "site.css",
            Format::CSS,
            ":root { --theme: red } .use { color: var(--theme) }",
        ),
        ("other.css", Format::CSS, ":root { --theme: blue }"),
    ]);
    let file = WorkspacePath::parse("site.css").expect("a path");
    let (edges, gaps) = catalog.outgoing(&file, None);
    let read: Vec<String> = edges
        .iter()
        .map(|edge| format!("{}:{:?}", edge.from.start().column, edge.to))
        .collect();
    assert_eq!(read.len(), 2, "{read:?}");
    assert!(
        read.iter().any(|edge| edge.contains("other.css")) && read.iter().any(|edge| edge.contains("site.css")),
        "{read:?}"
    );
    assert_eq!(gaps, Vec::new());
}

#[test]
fn a_partly_read_document_cannot_prove_a_missing_anchor() {
    let catalog = catalog(&[(
        "guide.html",
        Format::HTML,
        "<base href=\"{{dir}}/\"><p>Guide</p>",
    )]);
    let file = WorkspacePath::parse("guide.html").expect("a document");
    let failure = catalog
        .anchor(&file, "setup")
        .expect_err("the document is only partly read");
    assert_eq!(failure.missing_target, None);
    assert_eq!(
        failure.reason,
        "the anchor was not found in a partially read document"
    );
}

#[test]
fn a_table_written_with_the_default_schema_names_the_table_declared_without_it() {
    let catalog = catalog(&[
        (
            "a.sql",
            sql(),
            "-- dialect: postgresql\nCREATE TABLE teams (id int);\nCREATE TABLE other.pets (id int);\n",
        ),
        (
            "b.sql",
            sql(),
            "-- dialect: postgresql\nALTER TABLE x ADD FOREIGN KEY (t) REFERENCES \"public\".\"teams\"(id);\nALTER TABLE x ADD FOREIGN KEY (t) REFERENCES elsewhere.teams(id);\nALTER TABLE x ADD FOREIGN KEY (t) REFERENCES public.pets(id);\n",
        ),
    ]);
    let file = WorkspacePath::parse("a.sql").expect("a path");
    let teams = FileTarget::SqlTable { file, name: "teams".to_owned() };
    let Ok((found, gaps)) = catalog.incoming(&teams, Domain::Sql, &|| false) else {
        panic!("look up incoming references");
    };
    let sites = found
        .iter()
        .map(|edge| edge.from.to_string())
        .collect::<Vec<_>>();
    assert_eq!(sites, ["b.sql:2:46"]);
    assert_eq!(gaps, []);
}

#[test]
fn a_table_in_another_schema_is_not_named_by_a_reference_without_it() {
    let catalog = catalog(&[
        (
            "a.sql",
            sql(),
            "-- dialect: postgresql\nCREATE TABLE other.pets (id int);\n",
        ),
        (
            "b.sql",
            sql(),
            "-- dialect: postgresql\nALTER TABLE x ADD FOREIGN KEY (t) REFERENCES public.pets(id);\n",
        ),
    ]);
    let file = WorkspacePath::parse("a.sql").expect("a path");
    let pets = FileTarget::SqlTable { file, name: "other.pets".to_owned() };
    let Ok((found, _)) = catalog.incoming(&pets, Domain::Sql, &|| false) else {
        panic!("look up incoming references");
    };
    assert_eq!(found, []);
}

#[test]
fn the_uses_of_a_class_are_what_every_rule_that_names_it_reads() {
    let source =
        ":root { --x: 1; --y: 2; --z: 3 }\n.a { color: var(--x) }\n.b { color: var(--y) }\n.c, .a:hover { color: var(--z) }\n";
    let catalog = catalog(&[("site.css", Format::CSS, source)]);
    let file = WorkspacePath::parse("site.css").expect("a path");
    let name = code_contract::SymbolName::new(vec!["a".to_owned()]).expect("a name");
    let selector = code_contract::Selector::Symbol { file: file.clone(), name, line: None };
    let (_, extents) = catalog
        .select(&file, &selector)
        .expect("the class is declared");
    let (edges, gaps) = catalog.outgoing(&file, extents.as_deref());
    let read: Vec<String> = edges.iter().map(|edge| edge.from.to_string()).collect();
    assert_eq!(read, ["site.css:2:17", "site.css:4:27"]);
    assert_eq!(gaps, []);
}
