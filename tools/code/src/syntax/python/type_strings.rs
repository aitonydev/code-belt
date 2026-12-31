//! The strings of a Python file that hold a type: the type a `cast` names, and the bound, the
//! default and the constraints of a `TypeVar`. A type checker reads each as an annotation, and
//! reports a name in it that nothing declares.

use std::ops::Range;

use super::super::tree::{children, nodes};
use super::{Node, parsed};

/// The byte range of each such string. A string with a quote or an escape in it, such as
/// `"Literal['a']"`, is left out: a name there can be a value. `None` when the file does not parse.
pub(crate) fn type_strings(text: &str) -> Option<Vec<Range<usize>>> {
    let tree = parsed(text)?;
    Some(
        nodes(tree.root_node())
            .filter(|node| node.kind() == "call")
            .flat_map(|call| type_arguments(call, text))
            .filter(|argument| argument.kind() == "string" && is_plain(*argument, text))
            .map(|argument| argument.byte_range())
            .collect(),
    )
}

/// The arguments of a call that a type checker reads as types.
fn type_arguments<'t>(call: Node<'t>, text: &str) -> Vec<Node<'t>> {
    let called = call
        .child_by_field_name("function")
        .and_then(|function| text.get(function.byte_range()));
    let arguments = call
        .child_by_field_name("arguments")
        .map_or_default(children);
    let (named, placed): (Vec<_>, Vec<_>) = arguments
        .into_iter()
        .filter(|argument| argument.is_named() && argument.kind() != "comment")
        .partition(|argument| argument.kind() == "keyword_argument");
    match called.and_then(|name| name.rsplit('.').next()) {
        Some("cast") => placed.into_iter().take(1).collect(),
        Some("TypeVar") => placed
            .into_iter()
            .skip(1)
            .chain(
                named
                    .into_iter()
                    .filter_map(|argument| type_option(argument, text)),
            )
            .collect(),
        _ => Vec::new(),
    }
}

fn type_option<'t>(argument: Node<'t>, text: &str) -> Option<Node<'t>> {
    let name = text.get(argument.child_by_field_name("name")?.byte_range())?;
    matches!(name, "bound" | "default")
        .then(|| argument.child_by_field_name("value"))
        .flatten()
}

/// A string of one line with no prefix, no quote and no escape inside.
fn is_plain(string: Node<'_>, text: &str) -> bool {
    let written = text.get(string.byte_range()).unwrap_or_default();
    ['"', '\''].iter().any(|quote| {
        written
            .strip_prefix(*quote)
            .and_then(|rest| rest.strip_suffix(*quote))
            .is_some_and(|inside| !inside.contains(['"', '\'', '\\', '\n']))
    })
}
