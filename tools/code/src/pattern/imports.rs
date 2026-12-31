//! The names that one file imports, each with the module it comes from. This is the whole of the
//! name resolution of `match`: a captured name resolves through an import in its own file, and
//! through nothing else. A name that the file does not import resolves to no module.

use super::engine::Tree;
use super::grammar::Grammar;

/// The local name of each import of a file, with the module path it was imported from.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Imports {
    entries: Vec<(String, String)>,
    declared: Vec<String>,
}

impl Imports {
    pub(crate) fn of(tree: &Tree, grammar: Grammar) -> Self {
        let mut entries = Vec::new();
        let mut declared = Vec::new();
        for node in tree.root().dfs() {
            script_declaration(&node, grammar, &mut declared);
            match (grammar, node.kind().as_ref()) {
                (Grammar::Rust, "use_declaration") => {
                    if let Some(argument) = node.field("argument") {
                        rust_use(&argument, tree.get_text(), &mut entries);
                    }
                }
                (Grammar::TypeScript | Grammar::Tsx | Grammar::JavaScript, "import_statement") => {
                    script_import(&node, &mut entries);
                }
                (Grammar::Python, "import_from_statement") => {
                    python_import(&node, &mut entries);
                }
                _ => {}
            }
        }
        Self { entries, declared }
    }

    /// Whether the file declares `local` itself, as a variable, function, class or parameter. A
    /// name that the file declares and does not import is not an import from any module.
    pub(crate) fn declares(&self, local: &str) -> bool {
        self.declared.iter().any(|name| name == local)
    }

    /// The module that a local name was imported from, when the file imports the name.
    pub(crate) fn module_of(&self, local: &str) -> Option<&str> {
        self.entries
            .iter()
            .find(|(name, _)| name == local)
            .map(|(_, module)| module.as_str())
    }
}

type Node<'r> = ast_grep_core::Node<'r, ast_grep_core::tree_sitter::StrDoc<super::grammar::Structure>>;

/// Each path of a `use` tree of Rust binds its local name to the module before its item. A path
/// with no module part, such as `use name;`, and a glob bind no module.
fn rust_use(argument: &Node<'_>, text: &str, out: &mut Vec<(String, String)>) {
    for path in crate::syntax::rust::uses::uses(argument.get_inner_node(), text) {
        if let (Some(local), Some((module, _))) = (path.local.clone(), path.source())
            && !module.is_empty()
        {
            out.push((local, module));
        }
    }
}

/// The name that a declaration of TypeScript or JavaScript binds in its file, when the node is
/// one: a variable, a function, a class or a parameter named by a plain identifier.
fn script_declaration(node: &Node<'_>, grammar: Grammar, out: &mut Vec<String>) {
    if !matches!(
        grammar,
        Grammar::TypeScript | Grammar::Tsx | Grammar::JavaScript
    ) {
        return;
    }
    let field = match node.kind().as_ref() {
        "variable_declarator" | "function_declaration" | "class_declaration" => "name",
        "required_parameter" | "optional_parameter" => "pattern",
        _ => return,
    };
    if let Some(name) = node
        .field(field)
        .filter(|name| matches!(name.kind().as_ref(), "identifier" | "type_identifier"))
    {
        out.push(name.text().into_owned());
    }
}

/// An import statement of TypeScript or JavaScript: a default import, a named import or a namespace
/// import binds its local name to the specifier. A namespace names the module as a whole, so a
/// requirement on `v` in `v.string()` resolves to the module of `import * as v from "valibot"`.
fn script_import(node: &Node<'_>, out: &mut Vec<(String, String)>) {
    let Some(source) = node.field("source") else {
        return;
    };
    let specifier = source
        .text()
        .trim_matches(|c| c == '\'' || c == '"' || c == '`')
        .to_owned();
    for clause in node
        .named_children()
        .filter(|child| child.kind() == "import_clause")
    {
        for part in clause.named_children() {
            import_part(&part, &specifier, out);
        }
    }
}

/// One part of an import clause: a default import binds its name, a namespace import binds its name
/// to the module, and a named list binds each of its names.
fn import_part(part: &Node<'_>, specifier: &str, out: &mut Vec<(String, String)>) {
    match part.kind().as_ref() {
        "identifier" => out.push((part.text().into_owned(), specifier.to_owned())),
        "namespace_import" => out.extend(
            part.named_children()
                .filter(|name| name.kind() == "identifier")
                .map(|name| (name.text().into_owned(), specifier.to_owned())),
        ),
        "named_imports" => {
            for specifier_node in part.named_children() {
                named_specifier(&specifier_node, specifier, out);
            }
        }
        _ => {}
    }
}

fn named_specifier(node: &Node<'_>, specifier: &str, out: &mut Vec<(String, String)>) {
    if node.kind() != "import_specifier" {
        return;
    }
    let Some(name) = node.field("name") else {
        return;
    };
    let local = node.field("alias").map_or_else(
        || name.text().into_owned(),
        |alias| alias.text().into_owned(),
    );
    out.push((local, specifier.to_owned()));
}

/// A `from` import of Python binds each name that it lists to the module that it names. A
/// wildcard binds no name, and a plain `import` binds the module as a whole, which is not a member
/// of it, so neither is recorded.
fn python_import(node: &Node<'_>, out: &mut Vec<(String, String)>) {
    let Some(module) = node.field("module_name") else {
        return;
    };
    let module_range = module.range();
    let specifier = module.text().into_owned();
    let names = node
        .named_children()
        .filter(|part| part.range() != module_range)
        .filter_map(|part| match part.kind().as_ref() {
            "dotted_name" => Some(part),
            "aliased_import" => part.field("alias"),
            _ => None,
        });
    out.extend(names.map(|name| (name.text().into_owned(), specifier.clone())));
}

#[cfg(test)]
#[path = "imports_tests.rs"]
mod tests;
