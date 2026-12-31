//! What a Java, Go or Ruby file could name in other files: its package, its imports, what it
//! declares outside its functions, and the first place that its code spells each name.

use std::collections::BTreeMap;
use std::ops::Range;

use tree_sitter::Node;

use super::super::tree::{child, children, nodes};
use super::Grammar;
use super::names::quoted;

/// The names of one file.
#[derive(Default)]
pub(crate) struct Links {
    /// The package that the file declares; empty for a Java file of the unnamed package.
    pub(crate) package: String,
    pub(crate) imports: Vec<Import>,
    /// The names that another file can use: the types of a Java file; the functions, methods, types,
    /// constants and variables of a Go file; the constants of a Ruby file.
    pub(crate) declares: Vec<String>,
    /// Each name that the code spells, outside strings and comments, at its first place.
    pub(crate) names: BTreeMap<String, Range<usize>>,
    /// Each dotted name of a Java file, at its first place.
    pub(crate) dotted: BTreeMap<String, Range<usize>>,
}

/// One import statement.
pub(crate) struct Import {
    /// What it names: a dotted Java name, or a Go import path.
    pub(crate) path: String,
    pub(crate) at: Range<usize>,
    /// `import a.b.*` in Java.
    pub(crate) wildcard: bool,
}

/// The names of a file, or `None` when its text does not parse.
pub(crate) fn links(text: &str, grammar: Grammar) -> Option<Links> {
    let tree = grammar.tree(text)?;
    let root = tree.root_node();
    let spelled = |node: Node<'_>| text.get(node.byte_range()).unwrap_or_default().to_owned();
    let mut found = Links::default();
    for node in nodes(root) {
        match node.kind() {
            "package_declaration" | "package_clause" => {
                found.package = named_child(node).map_or_else(String::new, spelled);
            }
            "import_declaration" if grammar == Grammar::Java => found.imports.extend(java_import(text, node)),
            "import_spec" => found.imports.extend(go_import(text, node)),
            "scoped_identifier" | "scoped_type_identifier" | "field_access" => {
                let dotted: String = spelled(node).split_whitespace().collect();
                found
                    .dotted
                    .entry(dotted)
                    .or_insert_with(|| node.byte_range());
            }
            _ if node.child_count() == 0 && is_name(node) && !quoted(node) => {
                found
                    .names
                    .entry(spelled(node))
                    .or_insert_with(|| node.byte_range());
            }
            _ => {}
        }
    }
    found.declares = declared(root, grammar).into_iter().map(spelled).collect();
    Some(found)
}

fn is_name(node: Node<'_>) -> bool {
    node.kind().ends_with("identifier") || node.kind() == "constant"
}

/// The names that a file declares for other files.
fn declared(root: Node<'_>, grammar: Grammar) -> Vec<Node<'_>> {
    match grammar {
        Grammar::Java => children(root)
            .into_iter()
            .filter_map(|node| node.child_by_field_name("name"))
            .collect(),
        Grammar::Go => children(root).into_iter().flat_map(go_names).collect(),
        Grammar::Ruby => nodes(root).filter_map(ruby_name).collect(),
        Grammar::Python => Vec::new(),
    }
}

/// The names of one declaration of a Go file. A grouped declaration holds one node for each.
fn go_names(declaration: Node<'_>) -> Vec<Node<'_>> {
    let mut cursor = declaration.walk();
    let own: Vec<_> = declaration
        .children_by_field_name("name", &mut cursor)
        .collect();
    let grouped = matches!(
        declaration.kind(),
        "type_declaration" | "const_declaration" | "var_declaration" | "var_spec_list"
    );
    if grouped {
        children(declaration)
            .into_iter()
            .flat_map(go_names)
            .collect()
    } else {
        own
    }
}

/// The last constant of a class, module or constant that a Ruby file defines.
fn ruby_name(node: Node<'_>) -> Option<Node<'_>> {
    let name = match node.kind() {
        "class" | "module" => node.child_by_field_name("name")?,
        "assignment" => node
            .child_by_field_name("left")
            .filter(|left| left.kind() == "constant")?,
        _ => return None,
    };
    Some(name.child_by_field_name("name").unwrap_or(name))
}

fn named_child(node: Node<'_>) -> Option<Node<'_>> {
    children(node).into_iter().find(|child| {
        matches!(
            child.kind(),
            "scoped_identifier" | "identifier" | "package_identifier"
        )
    })
}

fn java_import(text: &str, node: Node<'_>) -> Option<Import> {
    let name = named_child(node)?;
    let path = text.get(name.byte_range())?.split_whitespace().collect();
    Some(Import { path, at: name.byte_range(), wildcard: child(node, "asterisk").is_some() })
}

fn go_import(text: &str, node: Node<'_>) -> Option<Import> {
    let path = node.child_by_field_name("path")?;
    let inside = path.start_byte() + 1..path.end_byte().checked_sub(1)?;
    Some(Import { path: text.get(inside.clone())?.to_owned(), at: inside, wildcard: false })
}

#[cfg(test)]
mod tests {
    use super::{Grammar, links};

    #[test]
    fn a_java_file_names_its_package_imports_types_and_every_name_of_its_code() {
        let text = "package a.b;\nimport a.c.One;\nimport static a.c.Two.make;\nimport a.d.*;\n// Ghost\nclass Here { One one = make(a.e.Far.at); String s = \"Text\"; class In {} }\nrecord Also(int x) {}\n";
        let found = links(text, Grammar::Java).expect("Java parses");
        assert_eq!(found.package, "a.b");
        let imports: Vec<_> = found
            .imports
            .iter()
            .map(|import| (import.path.as_str(), import.wildcard))
            .collect();
        assert_eq!(
            imports,
            [("a.c.One", false), ("a.c.Two.make", false), ("a.d", true)]
        );
        assert_eq!(found.declares, ["Here", "Also"]);
        assert!(found.names.contains_key("String"));
        assert!(!found.names.contains_key("Ghost") && !found.names.contains_key("Text"));
        assert!(found.dotted.contains_key("a.e.Far.at"));
    }

    #[test]
    fn a_go_file_declares_its_grouped_names_and_its_methods() {
        let text = "package p\n\nimport (\n\t\"m/q\"\n\tx \"m/r\"\n)\n\nconst (\n\tLow = iota\n\tHigh\n)\n\nvar a, b = 1, 2\n\ntype T struct{ Field int }\n\nfunc (t *T) Run() { local := q.Go(); _ = local }\nfunc New() *T { return nil }\n";
        let found = links(text, Grammar::Go).expect("Go parses");
        assert_eq!(found.package, "p");
        assert_eq!(
            found
                .imports
                .iter()
                .map(|import| import.path.as_str())
                .collect::<Vec<_>>(),
            ["m/q", "m/r"]
        );
        assert_eq!(found.declares, ["Low", "High", "a", "b", "T", "Run", "New"]);
        assert!(found.names.contains_key("Go") && found.names.contains_key("local"));
    }

    #[test]
    fn a_ruby_file_declares_the_last_constant_of_each_definition() {
        let text = "module Shop\n  class Cart::Item < Base\n    LIMIT = 3\n    def go = Tax.new\n  end\nend\n";
        let found = links(text, Grammar::Ruby).expect("Ruby parses");
        assert_eq!(found.declares, ["Shop", "Item", "LIMIT"]);
        assert!(found.names.contains_key("Tax") && found.names.contains_key("Base"));
    }
}
