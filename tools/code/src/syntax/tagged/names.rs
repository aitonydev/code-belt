//! Where a Python, Go, Java or Ruby file spells a name as code: every leaf of its syntax tree with
//! that text, outside a string and a comment, and where its outline declares the name.

use std::borrow::Cow;
use std::ops::Range;
use std::path::Path;

use code_contract::WorkspacePath;
use tree_sitter::Node;

use super::super::tree::{ancestors, nodes};
use super::super::{NameInFile, language, outline};
use super::Grammar;

/// What the file says about `name`. `None`: no grammar reads the file, or it does not parse.
pub(crate) fn name_in_file(text: &str, file: &WorkspacePath, name: &str) -> Option<NameInFile> {
    let grammar = Grammar::of(language::of(Path::new(file.as_str()))?)?;
    let tree = grammar.tree(text)?;
    let code = nodes(tree.root_node())
        .filter(|node| node.child_count() == 0 && text.get(node.byte_range()) == Some(name) && !quoted(*node))
        .map(|node| node.start_byte())
        .collect();
    let declares = outline::outline(text, file)?
        .declared(&[name.to_owned()])
        .into_iter()
        .map(|declared| declared.start)
        .filter(|start| grammar != Grammar::Go || !names_an_embedded_field(tree.root_node(), *start))
        .collect();
    Some(NameInFile { code, declares, ..NameInFile::default() })
}

/// Whether the place names an embedded field of Go. The type names the field, so the place is a
/// use of that type, not a second declaration of its name.
fn names_an_embedded_field(root: Node<'_>, start: usize) -> bool {
    root.descendant_for_byte_range(start, start)
        .into_iter()
        .flat_map(ancestors)
        .find(|outer| outer.kind() == "field_declaration")
        .is_some_and(|field| field.child_by_field_name("name").is_none())
}

/// The Ruby source with each comment blanked, byte for byte: a comment spells a name that no code
/// calls. Text that does not parse is returned whole, so every name in it stays.
pub(crate) fn ruby_code(text: &str) -> Cow<'_, str> {
    let Some(tree) = Grammar::Ruby.tree(text) else {
        return Cow::Borrowed(text);
    };
    let mut code = text.as_bytes().to_vec();
    for comment in nodes(tree.root_node()).filter(|node| node.kind() == "comment") {
        let bytes = code.get_mut(comment.byte_range()).into_iter().flatten();
        bytes
            .filter(|byte| **byte != b'\n')
            .for_each(|byte| *byte = b' ');
    }
    String::from_utf8(code).map_or(Cow::Borrowed(text), Cow::Owned)
}

/// The bytes of each comment of the file. `None` when it does not parse.
pub(crate) fn comments(text: &str, grammar: Grammar) -> Option<Vec<Range<usize>>> {
    of_kinds(text, grammar, &["comment"])
}

/// The bytes of each string and comment of the file. `None` when it does not parse.
pub(crate) fn quotes(text: &str, grammar: Grammar) -> Option<Vec<Range<usize>>> {
    of_kinds(text, grammar, &["string", "comment"])
}

fn of_kinds(text: &str, grammar: Grammar, kinds: &[&str]) -> Option<Vec<Range<usize>>> {
    let tree = grammar.tree(text)?;
    let found = nodes(tree.root_node()).filter(|node| kinds.iter().any(|kind| node.kind().contains(kind)));
    Some(found.map(|node| node.byte_range()).collect())
}

/// Whether the node is inside a string, a character or a comment, by the kind names every
/// grammar uses.
pub(super) fn quoted(node: Node<'_>) -> bool {
    ancestors(node).any(|outer| {
        ["string", "character", "comment"]
            .iter()
            .any(|kind| outer.kind().contains(kind))
    })
}
