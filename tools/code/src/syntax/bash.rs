//! The outline of a Bash script, read from its Tree-sitter syntax tree: each function and each
//! variable that the script assigns outside a function. A script has no export statement, so no
//! declaration of this outline is marked as exported.

use code_contract::SymbolKind;
use tree_sitter::{Language, Node};

use super::outline::{Item, Outline};
use super::tree::{children, one_line, parse};

fn language() -> Language {
    tree_sitter_bash::LANGUAGE.into()
}

pub(super) fn outline(text: &str) -> Option<Outline> {
    let tree = parse(text, &language())?;
    let items = children(tree.root_node())
        .into_iter()
        .filter_map(|statement| declaration(statement, text))
        .collect();
    Some(Outline { items, ..Outline::default() })
}

fn declaration(statement: Node<'_>, text: &str) -> Option<Item> {
    match statement.kind() {
        "function_definition" => {
            let name = statement.child_by_field_name("name")?;
            let body = statement.child_by_field_name("body")?;
            Some(Item::from_bytes(
                text,
                name.byte_range(),
                SymbolKind::Function,
                one_line(text, statement.start_byte()..body.start_byte()),
                statement.byte_range(),
                Vec::new(),
            ))
        }
        "variable_assignment" => {
            let name = statement.child_by_field_name("name")?;
            Some(Item::from_bytes(
                text,
                name.byte_range(),
                SymbolKind::Variable,
                one_line(text, name.byte_range()),
                statement.byte_range(),
                Vec::new(),
            ))
        }
        _ => None,
    }
}

/// Whether `source` could spell `name` in its code: a script names a symbol of another language
/// only through that name's characters, written out or made by its escapes. A syntax error later
/// in a script cannot turn a leading comment into a binding. Keep substitutions, quoted text,
/// heredocs and recovery nodes as candidates.
pub(crate) fn may_name(source: &str, name: &str) -> bool {
    if name.is_empty() {
        return true;
    }
    spells_in_code(source, name) || source.contains('\\') && spells_in_code(&super::spelling::unescaped(source), name)
}

/// Whether `text` holds `name` as a whole word after its leading comments.
fn spells_in_code(text: &str, name: &str) -> bool {
    if !text.contains(name) {
        return false;
    }
    let Some(tree) = super::tree::parse_tree(text, &language()) else {
        return true;
    };
    let root = tree.root_node();
    let mut cursor = root.walk();
    let after = root
        .named_children(&mut cursor)
        .take_while(|node| node.kind() == "comment" && !node.has_error())
        .last()
        .map_or(0, |node| node.end_byte());
    super::spelling::has_word(&text[after..], name)
}

#[cfg(test)]
mod tests;
