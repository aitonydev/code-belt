//! Code Belt blocks embedded in a document, read by the grammar of their language. A block is often a
//! fragment, such as a doctest or statements outside a function, so it may parse only in part: its
//! declarations come from the parts that parse, and each part that does not is named as unread.

use tree_sitter::{Language, Node};

use super::{Document, FORMAT_DEPTH, Item, Kind, ParseFailure, Unread, tree};

/// The grammar that reads a block with this fence label.
pub(super) fn grammar(label: &str) -> Option<Language> {
    let grammars = [
        (
            &["javascript", "js", "jsx", "mjs", "cjs"][..],
            tree_sitter_javascript::LANGUAGE,
        ),
        (
            &["typescript", "ts", "mts", "cts"][..],
            tree_sitter_typescript::LANGUAGE_TYPESCRIPT,
        ),
        (&["tsx"][..], tree_sitter_typescript::LANGUAGE_TSX),
        (&["rust", "rs"][..], tree_sitter_rust::LANGUAGE),
        (
            &["python", "python3", "py", "pyi", "pycon"][..],
            tree_sitter_python::LANGUAGE,
        ),
        (&["go", "golang"][..], tree_sitter_go::LANGUAGE),
        (&["java"][..], tree_sitter_java::LANGUAGE),
        (&["ruby", "rb"][..], tree_sitter_ruby::LANGUAGE),
    ];
    grammars
        .into_iter()
        .find_map(|(aliases, grammar)| aliases.contains(&label).then(|| grammar.into()))
}

/// Reads a block whose lowercase fence label names a language Code Belt reads, or `None` for another
/// label; `shown` is the label as written.
pub(super) fn read_labelled(text: &str, label: &str, shown: &str) -> Option<Result<Document, ParseFailure>> {
    if ["eval-rst", "rst", "restructuredtext"].contains(&label) {
        return Some(Ok(super::rst::read(text)));
    }
    grammar(label).map(|grammar| read(text, &grammar, shown))
}

/// The declarations of the parts of a block that parse, and the parts that do not.
pub(super) fn read(text: &str, language: &Language, label: &str) -> Result<Document, ParseFailure> {
    let tree = tree::parse_tree(text, language).ok_or(ParseFailure::Syntax)?;
    let root = tree.root_node();
    if !tree::within_depth(root, FORMAT_DEPTH) {
        return Err(ParseFailure::Syntax);
    }
    let failed: Vec<_> = tree::nodes(root)
        .filter(|node| node.is_error() && !tree::ancestors(*node).skip(1).any(|outer| outer.is_error()))
        .map(|node| node.byte_range())
        .collect();
    let items = tree::nodes(root)
        .filter(|node| !failed.iter().any(|at| at.contains(&node.start_byte())))
        .filter_map(|node| declaration(node, text))
        .collect();
    let unread = failed
        .into_iter()
        .map(|at| Unread { at, reason: format!("Code Belt could not parse the embedded {label} source") })
        .collect();
    Ok(Document { items, unread, ..Document::default() })
}

/// The declaration kinds of each grammar, by the node that holds a name field.
const DECLARATIONS: [(&str, Kind); 15] = [
    ("function_declaration", Kind::Function),
    ("generator_function_declaration", Kind::Function),
    ("function_item", Kind::Function),
    ("function_definition", Kind::Function),
    ("method_declaration", Kind::Method),
    ("method", Kind::Method),
    ("singleton_method", Kind::Method),
    ("variable_declarator", Kind::Variable),
    ("const_item", Kind::Variable),
    ("class_declaration", Kind::Class),
    ("class_definition", Kind::Class),
    ("class", Kind::Class),
    ("interface_declaration", Kind::Interface),
    ("type_spec", Kind::TypeAlias),
    ("struct_item", Kind::Struct),
];

fn declaration(node: Node<'_>, text: &str) -> Option<Item> {
    let (_, kind) = DECLARATIONS
        .into_iter()
        .find(|(grammar, _)| node.kind() == *grammar)?;
    let name = node.child_by_field_name("name")?;
    [
        "identifier",
        "type_identifier",
        "field_identifier",
        "constant",
    ]
    .contains(&name.kind())
    .then(|| Item::new(text[name.byte_range()].to_owned(), name, node, kind))
}
