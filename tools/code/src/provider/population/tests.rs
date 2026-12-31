use lsp_types::{DocumentSymbol, Position, Range, SymbolKind};

use super::{Population, population_of};

fn symbol(name: &str, line: u32) -> DocumentSymbol {
    of_kind(name, line, SymbolKind::VARIABLE)
}

#[expect(
    deprecated,
    reason = "a DocumentSymbol of lsp-types must name its deprecated field"
)]
fn of_kind(name: &str, line: u32, kind: SymbolKind) -> DocumentSymbol {
    let range = Range::new(Position::new(line, 0), Position::new(line, 1));
    DocumentSymbol {
        name: name.to_owned(),
        detail: None,
        kind,
        tags: None,
        deprecated: None,
        range,
        selection_range: range,
        children: None,
    }
}

/// The names of the top-level population of the symbols.
fn judged(symbols: &[DocumentSymbol]) -> Vec<Vec<String>> {
    population_of(Population::TopLevel, symbols, "")
        .into_iter()
        .map(|named| named.name)
        .collect()
}

#[test]
fn a_name_that_the_runtime_reads_by_its_spelling_is_not_judged() {
    let symbols = [
        symbol("__all__", 0),
        symbol("__version__", 1),
        symbol("helper", 2),
        symbol("_private", 3),
        symbol("__", 4),
    ];
    let judged: Vec<Vec<String>> = population_of(Population::TopLevel, &symbols, "")
        .into_iter()
        .map(|named| named.name)
        .collect();
    assert_eq!(
        judged,
        [
            vec!["helper".to_owned()],
            vec!["_private".to_owned()],
            vec!["__".to_owned()]
        ]
    );
}

#[test]
fn a_property_listed_at_the_top_level_is_a_key_of_an_object_and_is_not_judged() {
    let symbols = [
        of_kind("resave", 0, SymbolKind::PROPERTY),
        of_kind("store", 1, SymbolKind::FIELD),
        symbol("app", 2),
    ];
    assert_eq!(judged(&symbols), [vec!["app".to_owned()]]);
}

#[test]
fn a_ruby_file_judges_its_methods_and_constants_under_their_holders() {
    let mut singleton = of_kind("<< self", 8, SymbolKind::NAMESPACE);
    singleton.children = Some(vec![of_kind("from", 9, SymbolKind::METHOD)]);
    let mut level = of_kind("SorbetLevel", 1, SymbolKind::CLASS);
    level.children = Some(vec![
        of_kind("initialize", 2, SymbolKind::METHOD),
        of_kind("true?", 3, SymbolKind::METHOD),
        of_kind("self.parse", 4, SymbolKind::METHOD),
        of_kind("name=", 5, SymbolKind::METHOD),
        of_kind("LEVELS", 6, SymbolKind::CONSTANT),
        of_kind("level", 7, SymbolKind::FIELD),
        singleton,
    ]);
    let mut utils = of_kind("RubyLsp", 0, SymbolKind::MODULE);
    utils.children = Some(vec![level]);
    let judged: Vec<String> = population_of(Population::RubyMembers, &[utils], "")
        .into_iter()
        .map(|named| named.name.join("."))
        .collect();
    assert_eq!(
        judged,
        [
            "RubyLsp",
            "RubyLsp.SorbetLevel",
            "RubyLsp.SorbetLevel.true?",
            "RubyLsp.SorbetLevel.parse",
            "RubyLsp.SorbetLevel.LEVELS",
            "RubyLsp.SorbetLevel.from"
        ]
    );
}
