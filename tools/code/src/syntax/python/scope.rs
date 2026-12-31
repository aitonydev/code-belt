//! What the text says of a name that a type checker reads nothing at, as in the branch of
//! `if not TYPE_CHECKING:`: the import that takes it, when nothing else binds it there.

use std::iter::once;
use std::ops::Range;

use super::super::tree::{ancestors, nodes};
use super::exports::binding;
use super::{Node, parsed};

/// The kinds of node that bind a name other than by a definition, an assignment or an import.
const BINDS: [&str; 14] = [
    "parameters",
    "lambda_parameters",
    "default_parameter",
    "typed_parameter",
    "typed_default_parameter",
    "list_splat_pattern",
    "dictionary_splat_pattern",
    "pattern_list",
    "tuple_pattern",
    "as_pattern_target",
    "named_expression",
    "for_in_clause",
    "global_statement",
    "nonlocal_statement",
];

/// The module, as a `from` statement writes it with its dots, that the name at these bytes is taken
/// from: the place stands in that statement, or in a function or module where only such statements
/// bind the name. None when the text does not say.
pub(crate) fn taken_from(text: &str, name: &Range<usize>) -> Option<String> {
    let tree = parsed(text)?;
    let place = tree
        .root_node()
        .descendant_for_byte_range(name.start, name.end)
        .filter(|place| place.kind() == "identifier")?;
    if let Some(module) = imported_at(place, text) {
        return Some(module);
    }
    let parent = place.parent()?;
    let names_a_part = |kind: &str, field: &str| parent.kind() == kind && parent.child_by_field_name(field) == Some(place);
    if names_a_part("attribute", "attribute") || names_a_part("keyword_argument", "name") {
        return None;
    }
    let spelled = text.get(name.clone())?;
    let bound = scopes(place)
        .map(|scope| bindings(scope, spelled, text))
        .find(|bound| !bound.is_empty())?;
    let mut modules = bound.into_iter().map(|place| imported_at(place, text));
    let first = modules.next()??;
    modules
        .all(|other| other.as_ref() == Some(&first))
        .then_some(first)
}

/// The functions around a place and its module, from the inside. A class binds nothing for the
/// functions that it holds.
fn scopes(place: Node<'_>) -> impl Iterator<Item = Node<'_>> {
    ancestors(place)
        .skip(1)
        .filter(|above| matches!(above.kind(), "function_definition" | "module"))
}

/// Where a scope itself, and no function inside it, binds the name.
fn bindings<'t>(scope: Node<'t>, spelled: &str, text: &str) -> Vec<Node<'t>> {
    nodes(scope)
        .filter(|node| node.kind() == "identifier" && text.get(node.byte_range()) == Some(spelled))
        .filter(|node| scopes(*node).next() == Some(scope))
        .filter(|node| {
            let binds = |above: Node<'_>| BINDS.contains(&above.kind());
            imported_at(*node, text).is_some() || binding(*node).is_some() || node.parent().is_some_and(binds)
        })
        .collect()
}

/// The module of the `from` statement that takes this name under its own name.
fn imported_at(name: Node<'_>, text: &str) -> Option<String> {
    let taken = name.parent().filter(|path| path.kind() == "dotted_name")?;
    let statement = once(taken)
        .chain(ancestors(taken))
        .find(|above| above.kind() == "import_from_statement")?;
    let module = statement.child_by_field_name("module_name")?;
    if module.byte_range().contains(&name.start_byte()) || taken.named_child_count() != 1 {
        return None;
    }
    Some(text.get(module.byte_range())?.split_whitespace().collect())
}

#[cfg(test)]
mod tests {
    use super::taken_from;

    fn last(text: &str) -> Option<String> {
        let at = text.rfind("Held").expect("the name");
        taken_from(text, &(at..at + "Held".len()))
    }

    #[test]
    fn a_name_is_taken_from_the_module_of_the_one_import_that_binds_it() {
        for (text, module) in [
            ("from .accept import Held\n", ".accept"),
            (
                "from ..a.b import (\n    Other,\n    Held as Kept,\n)\n",
                "..a.b",
            ),
            (
                "if x:\n    def f(name):\n        from .accept import Held\n        return Held\n",
                ".accept",
            ),
            ("from a import Held\ndef f():\n    return Held()\n", "a"),
        ] {
            assert_eq!(last(text).as_deref(), Some(module), "{text}");
        }
    }

    #[test]
    fn a_name_that_something_else_binds_stays_open() {
        for text in [
            "print(Held)\n",
            "from a import Held\ndef f(Held):\n    return Held\n",
            "from a import Held\nHeld = other\nprint(Held)\n",
            "try:\n    from a import Held\nexcept ImportError:\n    from b import Held\nprint(Held)\n",
            "from a import Held\nx.Held\n",
            "from a import Held\nf(Held=1)\n",
            "import Held\n",
        ] {
            assert_eq!(last(text), None, "{text}");
        }
    }
}
