use std::iter::successors;
use std::sync::LazyLock;

use tree_sitter::{Language, Node, Parser, Tree, TreeCursor};

use super::recent::Recent;

pub(super) fn parse(text: &str, language: &Language) -> Option<Tree> {
    parse_tree(text, language).filter(|tree| !tree.root_node().has_error())
}

static TREES: LazyLock<Recent<Language, Option<Tree>>> = LazyLock::new(Recent::new);

pub(super) fn parse_tree(text: &str, language: &Language) -> Option<Tree> {
    TREES.of(text, language.clone(), || read_tree(text, language))
}

fn read_tree(text: &str, language: &Language) -> Option<Tree> {
    let mut parser = Parser::new();
    parser.set_language(language).ok()?;
    parser.parse(text, None)
}

pub(super) fn ancestors(node: Node<'_>) -> impl Iterator<Item = Node<'_>> {
    successors(Some(node), Node::parent)
}

pub(super) fn nodes(root: Node<'_>) -> impl Iterator<Item = Node<'_>> {
    // Keep the path on the cursor. Recovering each parent from a node
    // repeatedly searches from the tree root in wide mappings.
    let mut cursor = root.walk();
    successors(Some(root), move |_| {
        let mut descend = true;
        while advance(&mut cursor, descend) {
            let node = cursor.node();
            if node.is_named() {
                return Some(node);
            }
            descend = false;
        }
        None
    })
}

pub(super) fn child<'tree>(node: Node<'tree>, kind: &str) -> Option<Node<'tree>> {
    node.named_children(&mut node.walk())
        .find(|child| child.kind() == kind)
}

pub(super) fn within_depth(root: Node<'_>, limit: u32) -> bool {
    let mut cursor = root.walk();
    while cursor.depth() <= limit {
        if !advance(&mut cursor, true) {
            return true;
        }
    }
    false
}

fn advance(cursor: &mut TreeCursor<'_>, descend: bool) -> bool {
    if descend && cursor.goto_first_child() {
        return true;
    }
    while !cursor.goto_next_sibling() {
        if !cursor.goto_parent() {
            return false;
        }
    }
    true
}

/// The bytes of a head, on one line: white space between its words becomes one space.
pub(super) fn one_line(text: &str, bytes: std::ops::Range<usize>) -> String {
    text.get(bytes)
        .unwrap_or_default()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

pub(super) fn children(node: Node<'_>) -> Vec<Node<'_>> {
    let mut cursor = node.walk();
    node.named_children(&mut cursor).collect()
}
