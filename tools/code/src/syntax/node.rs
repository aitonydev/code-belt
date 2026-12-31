//! The syntax nodes of declarations: the span of a declaration with the doc comments and attributes
//! attached above it, the names of the items that a text declares, and whether a text parses with
//! no syntax error. A doc comment, an attribute or a decorator is attached when no blank line and
//! no other comment separates it from the declaration below it. An inner doc comment belongs to the scope
//! that holds it, so it is never attached.

use std::ops::Range;

use code_contract::WorkspacePath;
use oxc::allocator::Allocator;
use oxc::ast::ast::Decorator;
use oxc::ast_visit::{Visit, walk};
use oxc::parser::Parser;
use oxc::span::Span;
use tree_sitter::{Node, Tree};

use super::tagged::Grammar;
use super::{byte, is_rust, outline, source_type, tagged_grammar, tree};

/// Whether the text parses in the language of its file, with no syntax error.
pub(crate) fn parses_cleanly(text: &str, file: &WorkspacePath) -> bool {
    if is_rust(file) {
        return rust_tree(text).is_some_and(|tree| !tree.root_node().has_error());
    }
    if let Some(grammar) = tagged_grammar(file) {
        return grammar
            .tree(text)
            .is_some_and(|tree| !tree.root_node().has_error());
    }
    let allocator = Allocator::default();
    let parsed = Parser::new(&allocator, text, source_type(file)).parse();
    !parsed.fatal_error && parsed.diagnostics.is_empty()
}

/// What a text declares when it is read alone, outside the bodies of functions.
pub(crate) struct Alone {
    /// The names of its items, in order.
    pub(crate) names: Vec<String>,
    /// How many declarations it holds, members included.
    pub(crate) count: usize,
    /// Whether it is written as the member of a class, which no script holds outside one.
    pub(crate) member: bool,
}

/// What the text declares: as a file of its own or, for a script or Java, as the body of a class
/// when alone it does not parse or declares nothing, as a constructor or a field does. `None` when
/// it parses as neither.
pub(crate) fn declared_alone(text: &str, file: &WorkspacePath) -> Option<Alone> {
    let read = |text: &str| {
        parses_cleanly(text, file)
            .then(|| outline::outline(text, file))
            .flatten()
    };
    let named = |items: &[outline::Item]| items.iter().map(|item| item.name.clone()).collect();
    let top = read(text).map(|alone| Alone { names: named(&alone.items), count: alone.walk().len(), member: false });
    if top.as_ref().is_some_and(|top| !top.names.is_empty()) {
        return top;
    }
    let has_members = !is_rust(file) && matches!(tagged_grammar(file), None | Some(Grammar::Java));
    let member = || {
        let class = has_members.then(|| read(&format!("class Holder {{\n{text}\n}}")))??;
        let [holder] = class.items.as_slice() else {
            return None;
        };
        Some(Alone { names: named(&holder.members), count: class.walk().len() - 1, member: true })
    };
    member().or(top)
}

/// How many declarations a text holds, members included. `None` when the text does not parse.
pub(crate) fn declaration_count(text: &str, file: &WorkspacePath) -> Option<usize> {
    outline::outline(text, file).map(|outline| outline.walk().len())
}

/// The bytes of the declaration whose name starts at `name_at`: its syntax node, from the first
/// doc comment or attribute attached above it to the end of the node. `None` when no outlined item
/// of the file starts at `name_at`.
pub(crate) fn declaration_span(text: &str, file: &WorkspacePath, name_at: usize) -> Option<Range<usize>> {
    let outline = outline::outline(text, file)?;
    let (_, item) = outline
        .walk()
        .into_iter()
        .find(|(_, item)| item.start == name_at)?;
    let node = item.node.0..item.node.1;
    let start = if is_rust(file) {
        rust_attached(text, &node)?
    } else if tagged_grammar(file) == Some(Grammar::Java) {
        java_attached(text, &node)?
    } else {
        script_attached(text, file, node.start)
    };
    Some(start..node.end)
}

/// The other names that one statement declares with the name that starts at `name_at`, as
/// `const [a, b]`, `const a = 1, b = 2` and `int a, b;` do, with the bytes of that statement.
pub(crate) fn declared_beside(text: &str, file: &WorkspacePath, name_at: usize) -> Option<(Range<usize>, Vec<String>)> {
    let outline = outline::outline(text, file)?;
    let items = outline.walk();
    let (path, item) = items.iter().find(|(_, item)| item.start == name_at)?;
    // A Go method whose type another file declares is held by an item of the method's own bytes.
    let others: Vec<String> = items
        .iter()
        .filter(|(other_path, other)| other.node == item.node && other.start != name_at && !path.starts_with(other_path))
        .map(|(_, other)| other.name.clone())
        .collect();
    (!others.is_empty()).then_some((item.node.0..item.node.1, others))
}

/// What deleting the Go declaration at `node`, whose name starts at `name_at`, removes: the node, or
/// the whole declaration of a spec that stands alone, since the spec alone would leave the keyword,
/// with the comments directly above. `None` in a file of another language.
pub(crate) fn go_deleted_span(text: &str, file: &WorkspacePath, name_at: usize, node: &Range<usize>) -> Option<Range<usize>> {
    (tagged_grammar(file) == Some(Grammar::Go)).then_some(())?;
    let tree = Grammar::Go.tree(text)?;
    let lone = lone_go_declaration(&tree, text, name_at);
    let node = lone.unwrap_or_else(|| node.clone());
    let start = attached_above(&tree, text, &node, attached_in_go)?;
    Some(start..node.end)
}

/// The Go declaration that holds the spec of the name at `name_at` and no other.
fn lone_go_declaration(tree: &Tree, text: &str, name_at: usize) -> Option<Range<usize>> {
    let name = tree
        .root_node()
        .descendant_for_byte_range(name_at, name_at + 1)?;
    let spec = tree::ancestors(name).find(|node| {
        matches!(
            node.kind(),
            "type_spec" | "type_alias" | "const_spec" | "var_spec"
        )
    })?;
    let declaration = spec.parent()?;
    let keyword = text
        .get(declaration.start_byte()..spec.start_byte())?
        .trim();
    ["type", "const", "var"]
        .contains(&keyword)
        .then(|| declaration.byte_range())
}

/// Whether a sibling above a Go declaration is a comment of its own line, with no blank line between
/// them.
fn attached_in_go(node: Node<'_>, text: &str, below: usize) -> bool {
    let line_start = text[..node.start_byte()].rfind('\n').map_or(0, |at| at + 1);
    node.kind() == "comment"
        && text[line_start..node.start_byte()].trim().is_empty()
        && only_space_between(text, node.end_byte(), below)
}

fn rust_tree(text: &str) -> Option<Tree> {
    tree::parse(text, &tree_sitter_rust::LANGUAGE.into())
}

/// The first byte of the doc comments and attributes that sit directly above the declaration at
/// `node`, or the start of the node when none does.
fn rust_attached(text: &str, node: &Range<usize>) -> Option<usize> {
    let tree = rust_tree(text)?;
    // The outline counts every comment and attribute before the item in; start from the item alone.
    let mut above = tree
        .root_node()
        .descendant_for_byte_range(node.start, node.start + 1);
    while let Some(parent) = above
        .and_then(|at| at.parent())
        .filter(|parent| parent.start_byte() == node.start && parent.end_byte() < node.end)
    {
        above = Some(parent);
    }
    let mut item = above?;
    while matches!(
        item.kind(),
        "attribute_item" | "line_comment" | "block_comment"
    ) {
        item = item.next_named_sibling()?;
    }
    attached_above(
        &tree,
        text,
        &(item.start_byte()..node.end),
        attached_in_rust,
    )
}

/// The first byte of the Javadoc comment that sits directly above the declaration at `node`,
/// or the start of the node when none does. Its annotations are part of the node already.
fn java_attached(text: &str, node: &Range<usize>) -> Option<usize> {
    attached_above(&Grammar::Java.tree(text)?, text, node, attached_in_java)
}

/// The first byte of the run of siblings above the declaration at `node` that `attached` accepts.
fn attached_above(tree: &Tree, text: &str, node: &Range<usize>, attached: fn(Node<'_>, &str, usize) -> bool) -> Option<usize> {
    let mut at = tree
        .root_node()
        .descendant_for_byte_range(node.start, node.end)?;
    while let Some(parent) = at
        .parent()
        .filter(|parent| parent.start_byte() == node.start && parent.end_byte() == node.end)
    {
        at = parent;
    }
    let mut start = node.start;
    let mut before = at.prev_sibling();
    while let Some(previous) = before.filter(|previous| attached(*previous, text, start)) {
        start = previous.start_byte();
        before = previous.prev_sibling();
    }
    Some(start)
}

/// Whether a sibling above a declaration is a Javadoc comment, with no blank line between them.
fn attached_in_java(node: Node<'_>, text: &str, below: usize) -> bool {
    node.kind() == "block_comment"
        && text[node.byte_range()].starts_with("/**")
        && only_space_between(text, node.end_byte(), below)
}

/// Whether a sibling above a declaration is one of its attributes or outer doc comments, with no
/// blank line between them.
fn attached_in_rust(node: Node<'_>, text: &str, below: usize) -> bool {
    let attribute = node.kind() == "attribute_item";
    let outer_doc = matches!(node.kind(), "line_comment" | "block_comment")
        && (0..node.child_count()).any(|index| {
            node.child(index)
                .is_some_and(|child| child.kind() == "outer_doc_comment_marker")
        });
    (attribute || outer_doc) && only_space_between(text, token_end(node, text), below)
}

/// The end of the text of a node without the line break that a line comment of this grammar takes.
fn token_end(node: Node<'_>, text: &str) -> usize {
    let own = text
        .get(node.start_byte()..node.end_byte())
        .unwrap_or_default();
    node.start_byte() + own.trim_end().len()
}

/// The first byte of the `JSDoc` comments and decorators that sit directly above the declaration
/// that starts at `node_start`, or `node_start` when none does.
fn script_attached(text: &str, file: &WorkspacePath, node_start: usize) -> usize {
    let allocator = Allocator::default();
    let parsed = Parser::new(&allocator, text, source_type(file)).parse();
    let mut decorators = Decorators::default();
    decorators.visit_program(&parsed.program);
    // Every comment and decorator of the file, last first. A JSDoc comment and a decorator attach;
    // any other comment ends the run.
    let mut marks: Vec<(usize, usize, bool)> = parsed
        .program
        .comments
        .iter()
        .map(|comment| {
            let attaches = comment.is_jsdoc();
            (byte(comment.span.start), byte(comment.span.end), attaches)
        })
        .chain(
            decorators
                .spans
                .iter()
                .map(|span| (byte(span.start), byte(span.end), true)),
        )
        .collect();
    marks.sort_by_key(|&(from, _, _)| std::cmp::Reverse(from));
    let mut start = node_start;
    for (from, to, attaches) in marks {
        if to > start {
            continue;
        }
        if !(attaches && only_space_between(text, to, start)) {
            break;
        }
        start = from;
    }
    start
}

/// The spans of the decorators of a file, in the order that the visitor meets them.
#[derive(Default)]
struct Decorators {
    spans: Vec<Span>,
}

impl<'a> Visit<'a> for Decorators {
    fn visit_decorator(&mut self, decorator: &Decorator<'a>) {
        self.spans.push(decorator.span);
        walk::walk_decorator(self, decorator);
    }
}

/// Whether the text between two places is white space with at most one line break, so that no
/// blank line separates them.
fn only_space_between(text: &str, from: usize, to: usize) -> bool {
    text.get(from..to)
        .is_some_and(|gap| gap.chars().all(char::is_whitespace) && gap.matches('\n').count() < 2)
}

#[cfg(test)]
#[path = "node_tests.rs"]
mod tests;
