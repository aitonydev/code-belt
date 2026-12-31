//! The words of a declaration: its kind, its export, its lines and its head, on one line.

use code_contract::{ShownDeclaration, SymbolKind};

/// The kind, the export, the lines and the head of a declaration, on one line.
pub(crate) fn about(declaration: &ShownDeclaration) -> String {
    let exported = if declaration.exported {
        "exported "
    } else {
        ""
    };
    let lines = declaration.lines;
    format!(
        "{exported}{} · lines {}–{} · {}",
        kind_words(declaration.kind),
        lines.first,
        lines.last,
        declaration.signature
    )
}

/// The words for each kind of declaration.
const KIND_WORDS: [(SymbolKind, &str); 27] = [
    (SymbolKind::Function, "function"),
    (SymbolKind::Class, "class"),
    (SymbolKind::Struct, "struct"),
    (SymbolKind::Trait, "trait"),
    (SymbolKind::Implementation, "implementation"),
    (SymbolKind::Interface, "interface"),
    (SymbolKind::Enum, "enum"),
    (SymbolKind::TypeAlias, "type alias"),
    (SymbolKind::Namespace, "namespace"),
    (SymbolKind::Variable, "variable"),
    (SymbolKind::Method, "method"),
    (SymbolKind::Property, "property"),
    (SymbolKind::Getter, "getter"),
    (SymbolKind::Setter, "setter"),
    (SymbolKind::EnumMember, "enum member"),
    (SymbolKind::Local, "local name"),
    (SymbolKind::Anchor, "anchor"),
    (SymbolKind::Element, "element"),
    (SymbolKind::Selector, "selector"),
    (SymbolKind::CustomProperty, "custom property"),
    (SymbolKind::Keyframes, "keyframes"),
    (SymbolKind::Id, "id"),
    (SymbolKind::Key, "key"),
    (SymbolKind::Heading, "heading"),
    (SymbolKind::Table, "table"),
    (SymbolKind::Column, "column"),
    (SymbolKind::Index, "index"),
];

fn kind_words(kind: SymbolKind) -> &'static str {
    KIND_WORDS
        .iter()
        .find_map(|(known, words)| (*known == kind).then_some(*words))
        .unwrap_or("declaration")
}
