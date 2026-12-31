//! The `use` trees of Rust: each path that a tree names, with the local name it binds. Every reader
//! of a `use` (the module graph, the re-exports of an outline and the imports of `match`) takes
//! its paths from here, so one `use` means one thing to all of them.

use std::ops::Range;

use tree_sitter::Node;

/// One path of a `use` tree.
pub(crate) struct Use {
    /// Each segment, the prefixes of enclosing lists included, as `["crate", "a", "b"]`.
    pub(crate) path: Vec<String>,
    /// The name the path binds in the file: its alias, or its last segment other than `self`.
    /// None for a glob.
    pub(crate) local: Option<String>,
    /// `use path::*`: every name of the module at `path` is a name of the file.
    pub(crate) glob: bool,
    /// The bytes of the leaf of the tree that names this path.
    pub(crate) range: Range<usize>,
}

impl Use {
    /// The module the bound item comes from and the item's own name, as `("crate::a", "b")`. A
    /// `self` in a list names its module, so `a::{self}` gives `("", "a")`. A glob names no item.
    pub(crate) fn source(&self) -> Option<(String, &str)> {
        if self.glob {
            return None;
        }
        let at = self.path.iter().rposition(|part| part != "self")?;
        let (module, rest) = self.path.split_at(at);
        Some((module.join("::"), rest.first()?.as_str()))
    }
}

/// Every path of the `use` tree `argument`, the argument of a `use` declaration.
pub(crate) fn uses(argument: Node<'_>, text: &str) -> Vec<Use> {
    let mut found = Vec::new();
    read(argument, text, &[], &mut found);
    found
}

fn read(node: Node<'_>, text: &str, prefix: &[String], found: &mut Vec<Use>) {
    let mut path = prefix.to_vec();
    match node.kind() {
        "scoped_use_list" => {
            path.extend(parts(node.child_by_field_name("path"), text));
            if let Some(list) = node.child_by_field_name("list") {
                read(list, text, &path, found);
            }
        }
        "use_list" => {
            let mut cursor = node.walk();
            for entry in node.named_children(&mut cursor) {
                read(entry, text, &path, found);
            }
        }
        _ => {
            path.extend(parts(Some(node), text));
            found.push(Use {
                local: binding(node, &path, text),
                glob: node.kind() == "use_wildcard",
                path,
                range: node.byte_range(),
            });
        }
    }
}

fn binding(node: Node<'_>, path: &[String], text: &str) -> Option<String> {
    match node.kind() {
        "use_as_clause" => node
            .child_by_field_name("alias")
            .map(|alias| word(alias, text)),
        "use_wildcard" => None,
        _ => path
            .iter()
            .rev()
            .find(|name| name.as_str() != "self")
            .cloned(),
    }
}

/// The segments of a path node, without a raw identifier's `r#`.
pub(crate) fn parts(node: Option<Node<'_>>, text: &str) -> Vec<String> {
    let Some(node) = node.filter(|part| !part.is_extra()) else {
        return Vec::new();
    };
    match node.kind() {
        "scoped_identifier" | "scoped_type_identifier" => {
            let mut path = parts(node.child_by_field_name("path"), text);
            path.extend(parts(node.child_by_field_name("name"), text));
            path
        }
        "use_as_clause" => parts(node.child_by_field_name("path"), text),
        "use_wildcard" => parts(node.named_child(0), text),
        _ => vec![word(node, text)],
    }
}

/// The text of a name, without a raw identifier's `r#`.
pub(crate) fn word(node: Node<'_>, text: &str) -> String {
    let raw = node.utf8_text(text.as_bytes()).unwrap_or_default();
    raw.strip_prefix("r#").unwrap_or(raw).to_owned()
}

#[cfg(test)]
#[path = "uses_tests.rs"]
mod tests;
