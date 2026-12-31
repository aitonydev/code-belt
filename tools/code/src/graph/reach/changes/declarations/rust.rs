//! The declarations of a Rust file: tree-sitter reads the items, and the tokens of each item give
//! the text of its parts. A module's items are qualified by the module's name.

use std::ops::Range;

use code_contract::SymbolName;
use tree_sitter::Node;

use super::{Item, Shape, Written, item_at, tokens_hash};
use crate::graph::rust::syntax;
use crate::syntax::rust::type_name;

pub(super) fn items(input: &Written<'_>) -> Option<Vec<Item>> {
    let tree = syntax::tree(input.text)?;
    let root = tree.root_node();
    let mut tokens = Vec::new();
    leaves(root, &mut tokens);
    let mut collected = Vec::new();
    scope(input, root, &tokens, &[], &mut collected)?;
    Some(collected)
}

/// The items of one scope, and the items of each module in it, each qualified by its holders. The
/// methods of an `impl` block are items of the scope that holds the block.
fn scope(
    input: &Written<'_>,
    root: Node<'_>,
    tokens: &[Range<usize>],
    holders: &[String],
    collected: &mut Vec<Item>,
) -> Option<()> {
    let mut cursor = root.walk();
    for child in root.named_children(&mut cursor) {
        if child.kind() == "impl_item" {
            implementation(input, child, tokens, holders, collected)?;
        }
        if !declaration(child.kind()) {
            continue;
        }
        let name = child.child_by_field_name("name")?;
        let mut qualified = holders.to_vec();
        qualified.push(name.utf8_text(input.text.as_bytes()).ok()?.to_owned());
        collected.push(item(input, child, name, tokens, &qualified)?);
        if child.kind() == "mod_item"
            && let Some(body) = child.child_by_field_name("body")
        {
            scope(input, body, tokens, &qualified, collected)?;
        }
    }
    Some(())
}

/// The methods of one `impl` block, each qualified by the name of its self type. A method of a
/// trait takes the same name, as the provider names it for `refs`.
fn implementation(
    input: &Written<'_>,
    node: Node<'_>,
    tokens: &[Range<usize>],
    holders: &[String],
    collected: &mut Vec<Item>,
) -> Option<()> {
    let owner = owner(input, node)?;
    let body = node.child_by_field_name("body")?;
    let mut cursor = body.walk();
    for method in body
        .named_children(&mut cursor)
        .filter(|child| child.kind() == "function_item")
    {
        let name = method.child_by_field_name("name")?;
        let mut qualified = holders.to_vec();
        qualified.push(owner.clone());
        qualified.push(name.utf8_text(input.text.as_bytes()).ok()?.to_owned());
        collected.push(item(input, method, name, tokens, &qualified)?);
    }
    Some(())
}

/// The self type of an `impl` block, as the provider names it: its identifier without generic
/// arguments. A type with no identifier, such as a slice, is named by its text without spaces.
fn owner(input: &Written<'_>, node: Node<'_>) -> Option<String> {
    let ty = node.child_by_field_name("type")?;
    let named = type_name(ty).unwrap_or(ty);
    let text = named.utf8_text(input.text.as_bytes()).ok()?;
    Some(text.split_whitespace().collect())
}

fn declaration(kind: &str) -> bool {
    matches!(
        kind,
        "function_item"
            | "const_item"
            | "static_item"
            | "struct_item"
            | "enum_item"
            | "union_item"
            | "trait_item"
            | "type_item"
            | "mod_item"
            | "macro_definition"
    )
}

fn item(input: &Written<'_>, node: Node<'_>, name: Node<'_>, tokens: &[Range<usize>], qualified: &[String]) -> Option<Item> {
    let start = node.start_byte();
    let end = node.end_byte();
    let head = node
        .child_by_field_name("body")
        .filter(|_| matches!(node.kind(), "function_item" | "mod_item"))
        .map_or(end, |body| body.start_byte());
    let visibility = node
        .named_child(0)
        .filter(|child| child.kind() == "visibility_modifier");
    let visibility_hash = visibility.map_or_else(String::new, |node| {
        tokens_hash(input.text, tokens, node.byte_range(), 0..0, "")
            .to_hex()
            .to_string()
    });
    let start = visibility.map_or(start, |node| node.end_byte());
    let signature = tokens_hash(input.text, tokens, start..head, name.byte_range(), "");
    let body = tokens_hash(input.text, tokens, head..end, 0..0, "");
    let shape = Shape { signature, body, visibility: visibility_hash };
    let qualified = SymbolName::new(qualified.to_vec()).ok()?;
    item_at(input, qualified, name.byte_range(), shape)
}

/// The leaves of the syntax tree, in order: the tokens that a change of formatting cannot alter.
fn leaves(node: Node<'_>, tokens: &mut Vec<Range<usize>>) {
    if node.kind().ends_with("comment") {
        return;
    }
    if node.child_count() == 0 {
        tokens.push(node.byte_range());
    } else {
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            leaves(child, tokens);
        }
    }
}
