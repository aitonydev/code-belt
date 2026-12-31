//! The import statements of a Python file: which modules they name, and where.

use std::ops::Range;

use super::{Node, children, parsed};

/// Whether an import statement of the text names the module `module`, as a segment of a dotted
/// path or as a name imported from its package. A text that cannot be parsed names nothing.
pub(crate) fn imports_module(text: &str, module: &str) -> bool {
    let Some(tree) = parsed(text) else {
        return false;
    };
    let mut imports = Vec::new();
    import_statements(tree.root_node(), &mut imports);
    imports.iter().any(|import| {
        text.get(import.byte_range())
            .unwrap_or_default()
            .split(|c: char| !(c.is_alphanumeric() || c == '_'))
            .any(|word| word == module)
    })
}

fn import_statements<'t>(node: Node<'t>, found: &mut Vec<Node<'t>>) {
    if matches!(node.kind(), "import_statement" | "import_from_statement") {
        found.push(node);
        return;
    }
    for child in children(node) {
        import_statements(child, found);
    }
}

/// The identifier that names each module an import statement of the text imports: the last part
/// of its dotted path, or each imported name of `from . import name`, where the name may be a
/// module of the package. A language provider resolves the module from that place. `None` when
/// the text does not parse.
pub(crate) fn import_modules(text: &str) -> Option<Vec<Range<usize>>> {
    let tree = parsed(text)?;
    let mut imports = Vec::new();
    import_statements(tree.root_node(), &mut imports);
    Some(imports.into_iter().flat_map(modules_of).collect())
}

fn modules_of(import: Node<'_>) -> Vec<Range<usize>> {
    let dotted = import
        .child_by_field_name("module_name")
        .and_then(|module| match module.kind() {
            "relative_import" => children(module)
                .into_iter()
                .find(|part| part.kind() == "dotted_name"),
            _ => Some(module),
        });
    if let Some(dotted) = dotted {
        return last_part(dotted).into_iter().collect();
    }
    let mut cursor = import.walk();
    import
        .children_by_field_name("name", &mut cursor)
        .filter_map(|name| last_part(name.child_by_field_name("name").unwrap_or(name)))
        .collect()
}

/// The last identifier of a dotted path.
fn last_part(dotted: Node<'_>) -> Option<Range<usize>> {
    children(dotted)
        .into_iter()
        .rev()
        .find(|part| part.kind() == "identifier")
        .map(|part| part.byte_range())
}

/// One import statement of a Python file.
pub(crate) struct Import {
    /// The dots before the module of a relative import; none for an absolute one.
    pub(crate) dots: usize,
    /// The dotted module; empty for `from . import name`.
    pub(crate) module: String,
    /// What `from` takes from the module, where each may be a module of its package.
    pub(crate) names: Vec<String>,
    /// Where the statement names the module.
    pub(crate) at: Range<usize>,
}

/// Every import of the text, one for each module it names, or `None` when it does not parse.
pub(crate) fn imports(text: &str) -> Option<Vec<Import>> {
    let tree = parsed(text)?;
    let mut statements = Vec::new();
    import_statements(tree.root_node(), &mut statements);
    let spelled = |at: &Range<usize>| -> String {
        text.get(at.clone())
            .unwrap_or_default()
            .split_whitespace()
            .collect()
    };
    let name_ranges = |statement: Node<'_>| {
        let mut cursor = statement.walk();
        let names: Vec<_> = statement
            .children_by_field_name("name", &mut cursor)
            .map(|name| {
                name.child_by_field_name("name")
                    .unwrap_or(name)
                    .byte_range()
            })
            .collect();
        names
    };
    Some(
        statements
            .into_iter()
            .flat_map(
                |statement| match statement.child_by_field_name("module_name") {
                    Some(module) => {
                        let path = spelled(&module.byte_range());
                        let relative = path.trim_start_matches('.');
                        let taken = name_ranges(statement).iter().map(spelled).collect();
                        vec![Import {
                            dots: path.len() - relative.len(),
                            module: relative.to_owned(),
                            names: taken,
                            at: module.byte_range(),
                        }]
                    }
                    None => name_ranges(statement)
                        .into_iter()
                        .map(|at| Import { dots: 0, module: spelled(&at), names: Vec::new(), at })
                        .collect(),
                },
            )
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::imports;

    #[test]
    fn each_import_gives_its_dots_its_module_and_the_names_it_takes() {
        let text = "import a.b, c as d\nfrom .. import e\nfrom .f.g import h as i, j\nfrom k import *\nif x:\n    import l\n";
        let found: Vec<_> = imports(text)
            .expect("Python parses")
            .into_iter()
            .map(|import| (import.dots, import.module, import.names.join(",")))
            .collect();
        let expected = [
            (0, "a.b", ""),
            (0, "c", ""),
            (2, "", "e"),
            (1, "f.g", "h,j"),
            (0, "k", ""),
            (0, "l", ""),
        ];
        assert_eq!(
            found,
            expected.map(|(dots, module, names)| (dots, module.to_owned(), names.to_owned()))
        );
    }
}
