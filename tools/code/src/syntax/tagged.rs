//! The outline of a Go, Java or Ruby file (Python has its own reader), read through the tags query that each grammar ships,
//! with the declarations that query leaves out: every definition it captures outside a function
//! body, nested by extent. The language server's document symbols stay the authority for `find`.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::sync::OnceLock;

use code_contract::{LanguageName, SymbolKind};
use tree_sitter::{Language, Node, Query, QueryCursor, StreamingIterator, Tree};

use self::annotations::Marked;
use super::outline::{Item, Outline};
use super::tree::{nodes, one_line, parse};

/// A grammar whose declarations come from its tags query.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Grammar {
    Python,
    Go,
    Java,
    Ruby,
}

// A spec or a field names several things at once, an embedded field is named by its type, and
// an interface method and a type alias are declarations that the grammar's tags query leaves out.
const GO: &str = "
(const_spec (identifier) @name) @definition.constant
(var_spec (identifier) @name) @definition.constant
(field_declaration (field_identifier) @name) @definition.field
(field_declaration !name type: [
  (type_identifier) @name
  (qualified_type name: (type_identifier) @name)
  (generic_type type: [(type_identifier) @name (qualified_type name: (type_identifier) @name)])
]) @definition.field
(method_elem name: (field_identifier) @name) @definition.method
(type_alias name: (type_identifier) @name) @definition.type
";

const JAVA: &str = "
(field_declaration declarator: (variable_declarator name: (identifier) @name)) @definition.field
(enum_declaration name: (identifier) @name) @definition.enum
(enum_constant name: (identifier) @name) @definition.field
(record_declaration name: (identifier) @name) @definition.class
(constructor_declaration name: (identifier) @name) @definition.constructor
";

const RUBY: &str = "
(assignment left: (constant) @name) @definition.constant
";

impl Grammar {
    /// The syntax tree of `text`, or `None` for a Java file whose escapes could make a token
    /// the grammar does not see: it is not read rather than misread.
    pub(super) fn tree(self, text: &str) -> Option<Tree> {
        let tree = parse(text, &self.language()).or_else(|| {
            let readable = match self {
                Self::Ruby => block_arguments::blanked(text),
                Self::Go => new_values::renamed(text),
                Self::Python | Self::Java => None,
            };
            readable.and_then(|readable| parse(&readable, &self.language()))
        })?;
        let quoted = |at: usize| {
            tree.root_node()
                .descendant_for_byte_range(at, at + 1)
                .is_some_and(names::quoted)
        };
        let misread = self == Self::Java && escapes::change_tokens(text, quoted);
        (!misread).then_some(tree)
    }

    pub(crate) fn of(language: LanguageName) -> Option<Self> {
        const GRAMMARS: [(LanguageName, Grammar); 4] = [
            (LanguageName::Python, Grammar::Python),
            (LanguageName::Go, Grammar::Go),
            (LanguageName::Java, Grammar::Java),
            (LanguageName::Ruby, Grammar::Ruby),
        ];
        GRAMMARS
            .into_iter()
            .find_map(|(named, grammar)| (named == language).then_some(grammar))
    }

    pub(super) fn language(self) -> Language {
        match self {
            Self::Python => tree_sitter_python::LANGUAGE.into(),
            Self::Go => tree_sitter_go::LANGUAGE.into(),
            Self::Java => tree_sitter_java::LANGUAGE.into(),
            Self::Ruby => tree_sitter_ruby::LANGUAGE.into(),
        }
    }

    fn query(self) -> Option<&'static Query> {
        static PYTHON: OnceLock<Option<Query>> = OnceLock::new();
        static GO_QUERY: OnceLock<Option<Query>> = OnceLock::new();
        static JAVA_QUERY: OnceLock<Option<Query>> = OnceLock::new();
        static RUBY_QUERY: OnceLock<Option<Query>> = OnceLock::new();
        let (cell, tags, extra) = match self {
            Self::Python => (&PYTHON, tree_sitter_python::TAGS_QUERY, ""),
            Self::Go => (&GO_QUERY, tree_sitter_go::TAGS_QUERY, GO),
            Self::Java => (&JAVA_QUERY, tree_sitter_java::TAGS_QUERY, JAVA),
            Self::Ruby => (&RUBY_QUERY, tree_sitter_ruby::TAGS_QUERY, RUBY),
        };
        cell.get_or_init(|| Query::new(&self.language(), &format!("{tags}\n{extra}")).ok())
            .as_ref()
    }

    /// The outline as the language reads it: a Go method under the type its receiver names, and
    /// the annotations that may register each Java declaration.
    fn own(self, text: &str, tree: &Tree, items: Vec<Item>) -> (Vec<Item>, Marked) {
        let none = Marked { registering: BTreeMap::new(), marks: BTreeMap::new(), heritage: BTreeMap::new() };
        match self {
            Self::Go => (receivers::held(text, items), none),
            Self::Java => {
                let imports = heritage::imports(text, tree);
                let mut marked = annotations::registering(text, &imports, &items);
                marked.heritage = heritage::of(text, tree, &imports, &items);
                (items, marked)
            }
            Self::Python | Self::Ruby => (items, none),
        }
    }

    /// The name and version of the grammar, as an answer labels a fact it gave.
    pub(crate) const fn program(self) -> (&'static str, &'static str) {
        match self {
            Self::Python => ("tree-sitter-python", "0.25.0"),
            Self::Go => ("tree-sitter-go", "0.25.0"),
            Self::Java => ("tree-sitter-java", "0.23.5"),
            Self::Ruby => ("tree-sitter-ruby", "0.23.1"),
        }
    }
}

/// One definition that the query captured.
struct Definition {
    node: Range<usize>,
    name: Range<usize>,
    kind: SymbolKind,
}

/// The outline of `text`, or `None` when it does not parse cleanly.
pub(crate) fn outline(text: &str, grammar: Grammar) -> Option<Outline> {
    let tree = grammar.tree(text)?;
    let query = grammar.query()?;
    let name = query.capture_index_for_name("name")?;
    let mut cursor = QueryCursor::new();
    let mut matches = cursor.matches(query, tree.root_node(), text.as_bytes());
    let mut found = Vec::new();
    while let Some(matched) = matches.next() {
        let named = matched
            .captures()
            .iter()
            .find(|capture| capture.index == name);
        let defined = matched.captures().iter().find_map(|capture| {
            Some((
                capture.node,
                kind(
                    query
                        .capture_names()
                        .get(usize::try_from(capture.index).ok()?)?,
                    capture.node,
                )?,
            ))
        });
        if let (Some(named), Some((node, kind))) = (named, defined) {
            found.push(Definition { node: node.byte_range(), name: named.node.byte_range(), kind });
        }
    }
    found.sort_by_key(|definition| (definition.node.start, usize::MAX - definition.node.end));
    found.dedup_by(|later, earlier| later.name == earlier.name);
    let items = nest(text, &mut found.into_iter().peekable(), &(0..usize::MAX));
    let (items, marked) = grammar.own(text, &tree, items);
    Some(Outline {
        items,
        decorators: marked.registering,
        marks: marked.marks,
        heritage: marked.heritage,
        ..Outline::default()
    })
}

/// The kind that each definition capture of a tags query names, as `definition.method`.
const KINDS: [(&str, SymbolKind); 10] = [
    ("definition.function", SymbolKind::Function),
    ("definition.method", SymbolKind::Method),
    ("definition.constructor", SymbolKind::Method),
    ("definition.class", SymbolKind::Class),
    ("definition.interface", SymbolKind::Interface),
    ("definition.module", SymbolKind::Namespace),
    ("definition.type", SymbolKind::TypeAlias),
    ("definition.enum", SymbolKind::Enum),
    ("definition.field", SymbolKind::Property),
    ("definition.constant", SymbolKind::Variable),
];

/// The byte where each name of a Go type alias, `type A = B`, starts.
pub(crate) fn go_alias_names(text: &str) -> BTreeSet<usize> {
    let Some(tree) = Grammar::Go.tree(text) else {
        return BTreeSet::new();
    };
    nodes(tree.root_node())
        .filter(|node| node.kind() == "type_alias")
        .filter_map(|alias| Some(alias.child_by_field_name("name")?.start_byte()))
        .collect()
}

/// The kind that a definition capture names. A type that Go declares by `type T struct` or
/// `type T interface` is a struct or an interface; the tags query names every type a type.
fn kind(capture: &str, node: Node<'_>) -> Option<SymbolKind> {
    let named = KINDS
        .into_iter()
        .find_map(|(name, kind)| (name == capture).then_some(kind))?;
    Some(
        match node
            .child_by_field_name("type")
            .map(|declared| declared.kind())
        {
            Some("struct_type") if named == SymbolKind::TypeAlias => SymbolKind::Struct,
            Some("interface_type") if named == SymbolKind::TypeAlias => SymbolKind::Interface,
            _ => named,
        },
    )
}

/// The definitions inside `within`, each holding the ones inside it. Two names of one node, as
/// `a, b int` declares, stand side by side. A definition inside a function or method is a local,
/// so it is read past and left out.
fn nest(text: &str, found: &mut std::iter::Peekable<impl Iterator<Item = Definition>>, within: &Range<usize>) -> Vec<Item> {
    let mut items = Vec::new();
    while let Some(definition) = found.next_if(|next| next.node.start < within.end && next.node != *within) {
        let members = nest(text, found, &definition.node);
        let members = match definition.kind {
            SymbolKind::Function | SymbolKind::Method => Vec::new(),
            _ => members,
        };
        let line_end = text[definition.name.end..]
            .find('\n')
            .map_or(text.len(), |offset| definition.name.end + offset);
        let head = one_line(
            text,
            definition.node.start..line_end.min(definition.node.end),
        );
        items.push(Item::from_bytes(
            text,
            definition.name,
            definition.kind,
            head,
            definition.node,
            members,
        ));
    }
    items
}

mod annotations;
mod block_arguments;
mod constants;
mod escapes;
mod extraction;
mod heritage;
mod imports;
mod links;
mod names;
mod new_values;
mod receivers;
mod usages;
mod visibility;
pub(crate) use constants::numbers_the_next;
pub(crate) use extraction::{Extraction, unextractable};
pub(crate) use imports::{import_places, unnamed_effects};
pub(crate) use links::Links;
pub(super) use links::links;
pub(crate) use names::{comments, name_in_file, quotes, ruby_code};
pub(crate) use usages::{identifiers, usages};
pub(crate) use visibility::hidden_method;

#[cfg(test)]
mod tests;
