//! The supertypes of each Java class and interface, with the module each was imported from: a
//! Spring Data repository is an interface that extends one of its repository types. The imports
//! that give a simple name its module are read here too.

use std::collections::BTreeMap;

use tree_sitter::{Node, Tree};

use crate::syntax::outline::Item;

/// The module of each single-type import of the file, by the simple name it binds. A wildcard or
/// static import binds no name that can be read here.
pub(super) fn imports(text: &str, tree: &Tree) -> BTreeMap<String, String> {
    let root = tree.root_node();
    let mut cursor = root.walk();
    root.children(&mut cursor)
        .filter(|node| node.kind() == "import_declaration")
        .filter_map(|node| {
            let written = text.get(node.byte_range())?.strip_prefix("import")?;
            let path = written.trim().trim_end_matches(';').trim();
            let (module, simple) = path.rsplit_once('.')?;
            let plain = |part: &str| {
                !part.is_empty()
                    && part
                        .chars()
                        .all(|c| c.is_alphanumeric() || c == '_' || c == '.')
            };
            (plain(module) && plain(simple) && !path.starts_with("static")).then(|| (simple.to_owned(), module.to_owned()))
        })
        .collect()
}

/// The clauses of a declaration that name its supertypes.
const CLAUSES: [&str; 3] = ["extends_interfaces", "superclass", "super_interfaces"];

/// The modules of the supertypes of each declaration in `items` that has any, by the first byte of
/// its name. `imports` maps a simple name to the module that a single-type import gives it.
pub(super) fn of(
    text: &str,
    tree: &Tree,
    imports: &BTreeMap<String, String>,
    items: &[Item],
) -> BTreeMap<usize, Vec<Option<String>>> {
    let mut found = BTreeMap::new();
    for item in items {
        let bases = tree
            .root_node()
            .descendant_for_byte_range(item.start, item.start + 1)
            .and_then(|name| name.parent())
            .map_or_else(Vec::new, |declaration| bases(text, declaration, imports));
        if !bases.is_empty() {
            found.insert(item.start, bases);
        }
    }
    found
}

/// The module of each type that a clause of the declaration names, `None` where it is not an
/// import or a qualified name.
fn bases(text: &str, declaration: Node<'_>, imports: &BTreeMap<String, String>) -> Vec<Option<String>> {
    let mut cursor = declaration.walk();
    declaration
        .children(&mut cursor)
        .filter(|clause| CLAUSES.contains(&clause.kind()))
        .flat_map(|clause| named_types(clause))
        .map(|node| {
            let written = text.get(node.byte_range()).unwrap_or_default();
            match written.rsplit_once('.') {
                Some((module, _)) => Some(module.to_owned()),
                None => imports.get(written).cloned(),
            }
        })
        .collect()
}

/// The type names inside a clause, at any depth: a generic's own name and its arguments alike.
fn named_types(clause: Node<'_>) -> Vec<Node<'_>> {
    let mut found = Vec::new();
    let mut stack = vec![clause];
    while let Some(node) = stack.pop() {
        if matches!(node.kind(), "type_identifier" | "scoped_type_identifier") {
            found.push(node);
            continue;
        }
        // The type arguments of a supertype (`JpaRepository<Pet, Integer>`) are not supertypes.
        let mut cursor = node.walk();
        stack.extend(
            node.children(&mut cursor)
                .filter(|child| child.kind() != "type_arguments"),
        );
    }
    found
}
