//! The Rust outline: the items outside function bodies, the members of types and modules, the
//! visibility of each item, and the parts that are not read.

use code_contract::SymbolKind;
use code_contract::{FactSource, SyntaxReason};

use super::outline;

/// The name and kind of each item of a text, outermost first, with the members under each.
type Shape = Vec<(String, SymbolKind, Vec<(String, SymbolKind)>)>;

fn shape(text: &str) -> Shape {
    outline(text)
        .expect("the text parses")
        .items
        .into_iter()
        .map(|item| {
            let members = item
                .members
                .into_iter()
                .map(|member| (member.name, member.kind))
                .collect();
            (item.name, item.kind, members)
        })
        .collect()
}

#[test]
fn each_function_of_a_text_is_listed_in_order() {
    let found = shape("fn a() {}\nfn b() {}\n");
    assert_eq!(
        found,
        [
            ("a".to_owned(), SymbolKind::Function, Vec::new()),
            ("b".to_owned(), SymbolKind::Function, Vec::new()),
        ]
    );
}

#[test]
fn the_members_of_types_and_modules_are_listed_and_a_function_body_is_not_read() {
    let text = "pub struct Point { x: i32 }\n\
                enum Shape { Circle, Square }\n\
                trait Area { fn area(&self) -> f64; }\n\
                impl Point { fn new() -> Self { fn inner() {} Point { x: 0 } } }\n\
                mod nested { pub fn deep() {} }\n\
                fn outer() { fn local() {} }\n";
    let found = shape(text);
    assert_eq!(
        found,
        [
            (
                "Point".to_owned(),
                SymbolKind::Struct,
                vec![("x".to_owned(), SymbolKind::Property)],
            ),
            (
                "Shape".to_owned(),
                SymbolKind::Enum,
                vec![
                    ("Circle".to_owned(), SymbolKind::EnumMember),
                    ("Square".to_owned(), SymbolKind::EnumMember),
                ],
            ),
            (
                "Area".to_owned(),
                SymbolKind::Trait,
                vec![("area".to_owned(), SymbolKind::Method)],
            ),
            (
                "Point".to_owned(),
                SymbolKind::Implementation,
                vec![("new".to_owned(), SymbolKind::Function)],
            ),
            (
                "nested".to_owned(),
                SymbolKind::Namespace,
                vec![("deep".to_owned(), SymbolKind::Function)],
            ),
            ("outer".to_owned(), SymbolKind::Function, Vec::new()),
        ]
    );
}

#[test]
fn an_item_is_exported_when_it_has_a_visibility() {
    let found = outline("pub fn a() {}\nfn b() {}\n").expect("the text parses");
    let exported: Vec<(&str, bool)> = found
        .items
        .iter()
        .map(|item| (item.name.as_str(), item.exported))
        .collect();
    assert_eq!(exported, [("a", true), ("b", false)]);
}

#[test]
fn each_fact_of_an_item_says_that_no_server_gave_it() {
    let found = outline("pub fn external() {}\n").expect("the text parses");
    let sources = found.items[0]
        .sources
        .as_ref()
        .expect("Rust sources are labeled");
    for source in [
        &sources.name,
        &sources.kind,
        &sources.tags,
        &sources.span,
        &sources.signature,
        &sources.exported,
        &sources.lines,
    ] {
        assert!(matches!(source, FactSource::Syntax { reason } if *reason == SyntaxReason::SemanticProviderNotReady));
    }
}

#[test]
fn a_macro_definition_is_listed_as_a_function() {
    let found = outline("macro_rules! m { () => {} }\nfn a() {}\n").expect("the text parses");
    let names: Vec<&str> = found.items.iter().map(|item| item.name.as_str()).collect();
    assert_eq!(names, ["m", "a"]);
    assert_eq!(found.items[0].kind, SymbolKind::Function);
    assert_eq!(found.unread.len(), 0);
}

#[test]
fn a_text_that_does_not_parse_has_no_outline() {
    assert!(outline("fn a( {").is_none());
}
