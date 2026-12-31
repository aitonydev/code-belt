//! Rust declarations and usage from the native syntax tree.

mod doctests;
pub(crate) mod edition;
pub(crate) mod macros;
pub(crate) mod scope;
pub(crate) mod uses;

use std::{collections::HashMap, iter::successors, ops::Range};

use code_contract::{EvidenceSource, Origin, Provider, ReExportSources, SyntaxReason, Usage};
use tree_sitter::{Node, Tree};

use super::outline::ReExport;
use super::tree::{self, ancestors, nodes};
use super::{Declared, NameInFile, Symbol, usage::Identifier};

const DECLARATIONS: &[&str] = &[
    "associated_type",
    "const_item",
    "enum_item",
    "enum_variant",
    "field_declaration",
    "function_item",
    "function_signature_item",
    "macro_definition",
    "mod_item",
    "static_item",
    "struct_item",
    "trait_item",
    "type_item",
    "union_item",
];

const IDENTIFIERS: &[&str] = &[
    "field_identifier",
    "identifier",
    "primitive_type",
    "self",
    "shorthand_field_identifier",
    "type_identifier",
];

const MACRO_KEYWORDS: &[&str] = &[
    "as",
    "async",
    "await",
    "become",
    "box",
    "break",
    "const",
    "continue",
    "crate",
    "dyn",
    "else",
    "enum",
    "extern",
    "false",
    "fn",
    "for",
    "if",
    "impl",
    "in",
    "let",
    "loop",
    "macro_rules",
    "match",
    "mod",
    "move",
    "mut",
    "pub",
    "ref",
    "return",
    "static",
    "struct",
    "super",
    "trait",
    "true",
    "try",
    "type",
    "unsafe",
    "use",
    "where",
    "while",
    "yield",
];

pub(crate) fn origin() -> Origin {
    Origin {
        source: EvidenceSource::Syntax,
        program: Provider { name: "tree-sitter-rust".to_owned(), version: "0.24.2".to_owned() },
    }
}

pub(crate) fn parse(text: &str) -> Option<Tree> {
    tree::parse(text, &tree_sitter_rust::LANGUAGE.into())
}

/// The macros of the standard library whose one string literal names a file that the compiler
/// reads, relative to the folder of the file that invokes them.
const INCLUDES: [&str; 3] = ["include", "include_str", "include_bytes"];

/// The bytes of the path, between its quotes, of each `include!`, `include_str!` and
/// `include_bytes!` of a file whose one argument is a plain string literal, in code and inside
/// other macros' bodies alike; or none when the file does not parse.
pub(crate) fn included_paths(text: &str) -> Option<Vec<Range<usize>>> {
    let tree = parse(text)?;
    Some(
        nodes(tree.root_node())
            .filter(|node| node.kind() == "identifier")
            .filter_map(|name| included_path(name, text))
            .collect(),
    )
}

fn included_path(name: Node<'_>, text: &str) -> Option<Range<usize>> {
    INCLUDES
        .contains(&text.get(name.byte_range())?)
        .then_some(())?;
    let bang = name.next_sibling().filter(|bang| bang.kind() == "!")?;
    let arguments = bang
        .next_sibling()
        .filter(|arguments| arguments.kind() == "token_tree")?;
    let literal = arguments
        .named_child(0)
        .filter(|literal| arguments.named_child_count() == 1 && literal.kind() == "string_literal")?;
    literal
        .named_child(0)
        .filter(|content| literal.named_child_count() == 1 && content.kind() == "string_content")
        .map(|content| content.byte_range())
}

/// Public Rust `use` declarations, expanded to one exported name each. A glob exports `*`.
pub(crate) fn re_exports(root: Node<'_>, text: &str, fallback_reason: SyntaxReason) -> Vec<ReExport> {
    let mut found = Vec::new();
    for declaration in nodes(root).filter(|node| {
        node.kind() == "use_declaration"
            && node
                .parent()
                .is_some_and(|parent| parent.kind() == "source_file")
    }) {
        let visible = tree::children(declaration).into_iter().any(|child| {
            child.kind() == "visibility_modifier" && matches!(text.get(child.byte_range()), Some("pub" | "pub(crate)"))
        });
        let Some(argument) = declaration
            .child_by_field_name("argument")
            .filter(|_| visible)
        else {
            continue;
        };
        for path in uses::uses(argument, text) {
            let (from, original) = path.source().map_or_else(
                || (path.path.join("::"), "*"),
                |(from, original)| (from, original),
            );
            let name = path.local.as_deref().unwrap_or("*");
            found.push(ReExport {
                name: name.to_owned(),
                original: original.to_owned(),
                start: path.range.start,
                end: path.range.end,
                from,
                sources: Some(re_export_sources(fallback_reason)),
            });
        }
    }
    found
}

const fn re_export_sources(reason: SyntaxReason) -> ReExportSources {
    ReExportSources {
        name: super::outline::syntax_source(reason),
        from: super::outline::syntax_source(reason),
        original: super::outline::syntax_source(reason),
        span: super::outline::syntax_source(reason),
    }
}

/// The identifier that names a declaration.
fn declared_name(node: Node<'_>) -> Option<Node<'_>> {
    DECLARATIONS.contains(&node.kind()).then_some(())?;
    node.child_by_field_name("name")
        .filter(|name| IDENTIFIERS.contains(&name.kind()) && declared(*name))
}

fn declared(node: Node<'_>) -> bool {
    let Some(parent) = node.parent() else {
        return false;
    };
    DECLARATIONS.contains(&parent.kind())
        && parent.child_by_field_name("name") == Some(node)
        && (parent.kind() != "field_declaration"
            || parent
                .parent()
                .and_then(|list| list.parent())
                .is_some_and(|holder| matches!(holder.kind(), "struct_item" | "union_item")))
}

fn spelled<'text>(node: Node<'_>, text: &'text str) -> Option<&'text str> {
    let name = text.get(node.byte_range())?;
    Some(name.strip_prefix("r#").unwrap_or(name))
}

fn name_range(node: Node<'_>, text: &str) -> Option<Range<usize>> {
    let name = spelled(node, text)?;
    Some(node.end_byte() - name.len()..node.end_byte())
}

pub(crate) fn type_name(node: Node<'_>) -> Option<Node<'_>> {
    match node.kind() {
        "generic_type" | "reference_type" => type_name(node.child_by_field_name("type")?),
        "scoped_type_identifier" => node.child_by_field_name("name"),
        "type_identifier" | "primitive_type" => Some(node),
        _ => None,
    }
}

/// Whether the item named at the byte `at` stands in an `impl Type`, not in a trait or its `impl`.
pub(crate) fn in_an_inherent_impl(text: &str, at: usize) -> bool {
    parse(text).is_some_and(|tree| {
        tree.root_node()
            .descendant_for_byte_range(at, at)
            .into_iter()
            .flat_map(ancestors)
            .find(|node| matches!(node.kind(), "impl_item" | "trait_item"))
            .is_some_and(|node| node.kind() == "impl_item" && node.child_by_field_name("trait").is_none())
    })
}

fn holder(node: Node<'_>) -> Option<Node<'_>> {
    match node.kind() {
        "impl_item" => type_name(node.child_by_field_name("type")?),
        "enum_item" | "mod_item" | "struct_item" | "trait_item" | "union_item" => node.child_by_field_name("name"),
        _ => None,
    }
}

fn qualified(node: Node<'_>, text: &str, wanted: &[String]) -> bool {
    let mut path = ancestors(node)
        .skip(2)
        .filter_map(holder)
        .filter_map(|node| spelled(node, text));
    wanted
        .iter()
        .rev()
        .all(|name| path.next() == Some(name.as_str()))
}

pub(crate) fn declarations(text: &str, name: &[String]) -> Option<Vec<Declared>> {
    let (wanted, holders) = name.split_last()?;
    let tree = parse(text)?;
    Some(
        nodes(tree.root_node())
            .filter(|node| declared(*node) && qualified(*node, text, holders))
            .filter_map(|node| {
                let range = if text.get(node.byte_range()) == Some(wanted.as_str()) {
                    node.byte_range()
                } else {
                    let range = name_range(node, text)?;
                    text.get(range.clone()).filter(|name| *name == wanted)?;
                    range
                };
                Some(Declared {
                    start: range.start,
                    end: range.end,
                    symbol: Symbol::Bound { scope: u32::try_from(range.start).unwrap_or(u32::MAX) },
                })
            })
            .collect(),
    )
}

pub(super) fn name_in_file(text: &str, name: &str) -> Option<NameInFile> {
    Some(
        names_in_tree(&parse(text)?, text)
            .remove(name)
            .unwrap_or_default(),
    )
}

/// What a parsed Rust file says about each name that it spells, read in one walk of its tree.
pub(super) fn names_in_tree(tree: &Tree, text: &str) -> HashMap<String, NameInFile> {
    let mut names: HashMap<&str, NameInFile> = HashMap::new();
    let spelling = |node| name_range(node, text).and_then(|range| Some((range.start, text.get(range)?)));
    // A declaration names its own name: a node finds its parent only by a search from the root.
    for node in nodes(tree.root_node()) {
        if let Some((start, spelled)) = spelling(node).filter(|_| IDENTIFIERS.contains(&node.kind())) {
            names.entry(spelled).or_default().code.insert(start);
        }
        if let Some((start, spelled)) = declared_name(node).and_then(spelling) {
            names.entry(spelled).or_default().declares.insert(start);
        }
    }
    doctests::include(tree, text, &mut names);
    names
        .into_iter()
        .map(|(name, found)| (name.to_owned(), found))
        .collect()
}

pub(crate) struct Read {
    pub identifiers: Vec<Identifier>,
    pub usages: HashMap<usize, Usage>,
}

pub(crate) fn read(text: &str) -> Option<Read> {
    let tree = parse(text)?;
    let mut identifiers = Vec::new();
    for node in nodes(tree.root_node()) {
        identifiers.extend(identifier(node, text));
        if let Some(literal) = text.get(node.byte_range()).filter(|_| format_literal(node)) {
            identifiers.extend(format_arguments(literal, node.start_byte()));
        }
    }
    identifiers.sort_unstable_by_key(|identifier| identifier.start);
    Some(Read { identifiers, usages: usages_in(&tree, text) })
}

/// What each name of a Rust text that is called does there. `None`: the text does not parse.
pub(crate) fn usages(text: &str) -> Option<HashMap<usize, Usage>> {
    parse(text).map(|tree| usages_in(&tree, text))
}

fn usages_in(tree: &Tree, text: &str) -> HashMap<usize, Usage> {
    let mut usages = HashMap::new();
    for callee in nodes(tree.root_node()).flat_map(called_names) {
        // Outgoing syntax lookups use the bare name, incoming native
        // references use the complete token.
        let start = callee.start_byte();
        usages.insert(start, Usage::Call);
        let bare = name_range(callee, text).filter(|range| range.start != start);
        usages.extend(bare.map(|range| (range.start, Usage::Call)));
    }
    usages
}

fn identifier(node: Node<'_>, text: &str) -> Option<Identifier> {
    let range = name_range(node, text)?;
    let ignored = |parent: Node<'_>| {
        matches!(
            parent.kind(),
            "attribute_item" | "inner_attribute_item" | "lifetime" | "label"
        )
    };
    let admitted = IDENTIFIERS.contains(&node.kind())
        && text.get(range.clone()) != Some("_")
        && !macro_keyword(node, text)
        && !ancestors(node).any(ignored);
    admitted.then(|| Identifier { start: range.start, end: range.end, declares: declared(node) })
}

fn macro_keyword(node: Node<'_>, text: &str) -> bool {
    node.kind() == "identifier"
        && node.parent().is_some_and(|parent| parent.kind() == "token_tree")
        // The source includes any raw-identifier prefix.
        && text.get(node.byte_range()).is_some_and(|word| MACRO_KEYWORDS.contains(&word))
}

fn called_names(node: Node<'_>) -> Vec<Node<'_>> {
    let named = |field| {
        node.child_by_field_name(field)
            .and_then(callee)
            .into_iter()
            .collect()
    };
    match node.kind() {
        "call_expression" => named("function"),
        "macro_invocation" => named("macro"),
        "token_tree" => macro_argument_calls(node),
        _ => Vec::new(),
    }
}

fn callee(node: Node<'_>) -> Option<Node<'_>> {
    match node.kind() {
        "field_expression" => node.child_by_field_name("field"),
        "generic_function" => callee(node.child_by_field_name("function")?),
        "scoped_identifier" => node.child_by_field_name("name"),
        "identifier" | "self" => Some(node),
        _ => None,
    }
}

/// The identifiers of a macro's tokens that parentheses follow.
fn macro_argument_calls(tokens: Node<'_>) -> Vec<Node<'_>> {
    let children: Vec<_> = tokens
        .children(&mut tokens.walk())
        .filter(|node| !node.is_extra())
        .collect();
    let is_called =
        |after: &Node<'_>| after.kind() == "token_tree" && after.child(0).is_some_and(|opening| opening.kind() == "(");
    children
        .iter()
        .zip(children.iter().skip(1))
        .filter(|(node, after)| node.kind() == "identifier" && is_called(after))
        .map(|(node, _)| *node)
        .collect()
}

fn format_literal(node: Node<'_>) -> bool {
    if !matches!(node.kind(), "string_literal" | "raw_string_literal") {
        return false;
    }
    let argument = node.parent().filter(|parent| parent.kind() == "token_tree");
    let Some(parent) = argument.and_then(|arguments| arguments.parent()) else {
        return false;
    };
    let mut earlier = successors(node.prev_sibling(), Node::prev_sibling).filter(|node| !node.is_extra());
    parent.kind() == "macro_invocation"
        && earlier
            .next()
            .is_some_and(|node| matches!(node.kind(), "(" | ","))
        && !earlier.any(|node| node.kind() == ",")
}

fn format_arguments(literal: &str, offset: usize) -> impl Iterator<Item = Identifier> + '_ {
    let mut openings = literal.match_indices('{').peekable();
    std::iter::from_fn(move || {
        loop {
            let (open, _) = openings.next()?;
            let start = open + 1;
            if openings.peek().is_some_and(|(next, _)| *next == start) {
                openings.next();
                continue;
            }
            let rest = literal.get(start..)?;
            let len = rest.find(|c: char| !(c == '_' || c.is_alphanumeric()))?;
            let name = rest.get(..len)?;
            if name.starts_with(|c: char| c == '_' || c.is_alphabetic())
                && rest
                    .get(len..)
                    .is_some_and(|tail| tail.starts_with(['}', ':']))
            {
                return Some(Identifier { start: offset + start, end: offset + start + len, declares: false });
            }
        }
    })
}

pub(crate) mod outline;

#[cfg(test)]
mod tests;
