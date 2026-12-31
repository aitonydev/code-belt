//! The names that a Python module exports by `__all__`, and the places that bind the module's own
//! names. An entry of `__all__` names what the module binds, so a rename of the one is a rename of
//! the other.

use std::ops::Range;

use super::super::tree::{ancestors, nodes};
use super::{Node, parsed};

pub(crate) struct Exports {
    /// The text inside each string of `__all__`.
    pub(crate) listed: Vec<Range<usize>>,
    /// Where each identifier starts that binds a name of the module: an import, a definition or an
    /// assignment outside every function and class.
    pub(crate) bound: Vec<usize>,
}

/// `None` when the file does not parse.
pub(crate) fn exports(text: &str) -> Option<Exports> {
    let tree = parsed(text)?;
    let listed = nodes(tree.root_node())
        .filter(|node| matches!(node.kind(), "assignment" | "augmented_assignment") && is_of_the_module(*node))
        .filter(|node| {
            node.child_by_field_name("left")
                .is_some_and(|left| text.get(left.byte_range()) == Some("__all__"))
        })
        .filter_map(|node| node.child_by_field_name("right"))
        .flat_map(nodes)
        .filter(|node| node.kind() == "string_content")
        .map(|node| node.byte_range())
        .collect();
    let bound = nodes(tree.root_node())
        .filter(|node| node.kind() == "identifier")
        .filter_map(|name| {
            binding(name)
                .filter(|holder| is_of_the_module(*holder))
                .map(|_| name.start_byte())
        })
        .collect();
    Some(Exports { listed, bound })
}

fn is_of_the_module(node: Node<'_>) -> bool {
    !ancestors(node).skip(1).any(|above| {
        matches!(
            above.kind(),
            "function_definition" | "class_definition" | "lambda"
        )
    })
}

/// The statement in which `name` is bound.
pub(super) fn binding(name: Node<'_>) -> Option<Node<'_>> {
    let parent = name.parent()?;
    let is = |field: &str| parent.child_by_field_name(field) == Some(name);
    match parent.kind() {
        "function_definition" | "class_definition" => is("name").then_some(parent),
        "assignment" => is("left").then_some(parent),
        "aliased_import" => is("alias").then_some(parent),
        "dotted_name" => parent
            .parent()
            .filter(|import| import.kind() == "import_from_statement")
            .filter(|import| import.child_by_field_name("module_name") != Some(parent)),
        _ => None,
    }
}
