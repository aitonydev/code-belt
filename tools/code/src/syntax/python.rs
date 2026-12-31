//! The outline of a Python file, read from its Tree-sitter syntax tree. Python has no export
//! statement, so no declaration of this outline is marked as exported.

use std::collections::BTreeMap;
use std::ops::Range;

use code_contract::SymbolKind;
use tree_sitter::Node;

use super::outline::{Item, Outline};
use super::tree::{ancestors, children, nodes, one_line, parse};

mod exports;
mod imports;
mod runtime;
mod scope;
mod type_strings;
pub(crate) use exports::exports;
pub(crate) use imports::{Import, import_modules, imports, imports_module};
pub(crate) use runtime::{Built, built_names, mentioned_in_a_sentence, named_in_strings, reads_own_names};
pub(crate) use scope::taken_from;
pub(crate) use type_strings::type_strings;

#[derive(Clone, Copy, PartialEq)]
enum Scope {
    Module,
    Class,
}

pub(crate) struct Identifier {
    pub(crate) bytes: Range<usize>,
    pub(crate) in_import: bool,
}

fn parsed(text: &str) -> Option<tree_sitter::Tree> {
    parse(text, &tree_sitter_python::LANGUAGE.into())
}

pub(crate) fn identifier_at(text: &str, byte: usize) -> Result<Option<Identifier>, String> {
    let tree = parsed(text).ok_or_else(|| "the Python source could not be parsed".to_owned())?;
    let identifier = tree
        .root_node()
        .descendant_for_byte_range(byte, byte + 1)
        .filter(|node| node.kind() == "identifier");
    Ok(identifier.map(|node| Identifier {
        bytes: node.byte_range(),
        in_import: ancestors(node).any(|parent| {
            matches!(
                parent.kind(),
                "import_statement" | "import_from_statement" | "future_import_statement"
            )
        }),
    }))
}

/// The bases, other than `object`, of the class that holds the member named at `line` and
/// `column`, both from 1; none for a name that no class holds directly. `None` when the file does
/// not parse.
pub(crate) fn bases_holding(text: &str, line: u32, column: u32) -> Option<Vec<String>> {
    let tree = parsed(text)?;
    let name = runtime::node_at(tree.root_node(), text, line, column)?;
    let class = ancestors(name)
        .filter(|node| matches!(node.kind(), "class_definition" | "function_definition"))
        .find(|node| node.child_by_field_name("name") != Some(name))
        .filter(|node| node.kind() == "class_definition");
    Some(class.map_or_else(Vec::new, |class| bases_of(class, text)))
}

/// The bases of a class, other than `object`, as they are written.
fn bases_of(class: Node<'_>, text: &str) -> Vec<String> {
    let written = class
        .child_by_field_name("superclasses")
        .map_or_else(Vec::new, children);
    written
        .into_iter()
        .filter(|base| !matches!(base.kind(), "keyword_argument" | "comment"))
        .filter_map(|base| text.get(base.byte_range()))
        .filter(|base| *base != "object")
        .map(str::to_owned)
        .collect()
}

/// A class at the top of a module: the byte of its name, its bases and the names that its body
/// assigns.
pub(crate) struct Class {
    pub(crate) name_at: usize,
    pub(crate) bases: Vec<String>,
    pub(crate) assigns: Vec<String>,
}

/// The classes at the top of a module, decorated or not. `None` when the file does not parse.
pub(crate) fn top_classes(text: &str) -> Option<Vec<Class>> {
    let tree = parsed(text)?;
    let classes = children(tree.root_node())
        .into_iter()
        .filter_map(|node| match node.kind() {
            "decorated_definition" => node.child_by_field_name("definition"),
            _ => Some(node),
        })
        .filter(|node| node.kind() == "class_definition");
    Some(classes.filter_map(|class| class_of(class, text)).collect())
}

fn class_of(class: Node<'_>, text: &str) -> Option<Class> {
    let name_at = class.child_by_field_name("name")?.start_byte();
    let body = class
        .child_by_field_name("body")
        .map_or_else(Vec::new, children);
    let assigns = body
        .into_iter()
        .filter_map(|statement| statement.named_child(0))
        .filter(|node| node.kind() == "assignment")
        .filter_map(|node| text.get(node.child_by_field_name("left")?.byte_range()))
        .map(str::to_owned)
        .collect();
    Some(Class { name_at, bases: bases_of(class, text), assigns })
}

/// Whether a class, a function or another block of the file holds no statement, which Python
/// refuses and tree-sitter reads without an error.
pub(crate) fn has_empty_block(text: &str) -> bool {
    fn empty(node: Node<'_>) -> bool {
        let holds_a_statement = |block: Node<'_>| {
            children(block)
                .iter()
                .any(|child| child.is_named() && child.kind() != "comment")
        };
        let bodiless = matches!(node.kind(), "class_definition" | "function_definition")
            && !node
                .child_by_field_name("body")
                .is_some_and(holds_a_statement);
        bodiless || (node.kind() == "block" && !holds_a_statement(node)) || children(node).into_iter().any(empty)
    }
    parsed(text).is_some_and(|tree| empty(tree.root_node()))
}

/// The bytes of the prose of a Python file: its comments, and each string that stands alone as a
/// statement, a docstring or a no-op that no code reads. `None` when the file does not parse.
pub(crate) fn prose(text: &str) -> Option<Vec<Range<usize>>> {
    fn walk(node: Node<'_>, found: &mut Vec<Range<usize>>) {
        let bare_string = node.kind() == "expression_statement"
            && node.named_child_count() == 1
            && node
                .named_child(0)
                .is_some_and(|child| child.kind() == "string");
        if node.kind() == "comment" || bare_string {
            found.push(node.byte_range());
            return;
        }
        for child in children(node) {
            walk(child, found);
        }
    }
    let tree = parsed(text)?;
    let mut found = Vec::new();
    walk(tree.root_node(), &mut found);
    Some(found)
}

/// String values passed as `id` to `pytest.param`, which name test cases but are not lookups.
pub(crate) fn pytest_param_ids(text: &str) -> Option<Vec<Range<usize>>> {
    fn parameter_id(node: Node<'_>, text: &str) -> Option<Range<usize>> {
        if node.kind() != "call"
            || node
                .child_by_field_name("function")
                .and_then(|function| text.get(function.byte_range()))
                != Some("pytest.param")
        {
            return None;
        }
        let arguments = node.child_by_field_name("arguments")?;
        children(arguments).into_iter().find_map(|argument| {
            let name = argument.child_by_field_name("name")?;
            if argument.kind() != "keyword_argument" || text.get(name.byte_range()) != Some("id") {
                return None;
            }
            argument
                .child_by_field_name("value")
                .filter(|value| value.kind() == "string")
                .map(|value| value.byte_range())
        })
    }
    let tree = parsed(text)?;
    Some(
        nodes(tree.root_node())
            .filter_map(|node| parameter_id(node, text))
            .collect(),
    )
}

pub(super) fn outline(text: &str) -> Option<Outline> {
    let tree = parsed(text)?;
    let root = tree.root_node();
    let mut decorators = BTreeMap::new();
    registering(root, text, &mut decorators);
    Some(Outline { items: declarations(root, text, Scope::Module), decorators, ..Outline::default() })
}

/// Decorators that only transform the definition they stand on, and so register it nowhere.
const TRANSFORMING: &[&str] = &[
    "staticmethod",
    "classmethod",
    "property",
    "cached_property",
    "functools.cached_property",
    "abstractmethod",
    "abc.abstractmethod",
    "dataclass",
    "dataclasses.dataclass",
    "functools.wraps",
    "wraps",
    "functools.cache",
    "cache",
    "functools.lru_cache",
    "lru_cache",
    "functools.total_ordering",
    "total_ordering",
    "override",
    "typing.override",
    "overload",
    "typing.overload",
    "final",
    "typing.final",
    // https://docs.python.org/3/library/contextlib.html: a factory for `with` statements.
    "contextlib.contextmanager",
    "contextmanager",
    "contextlib.asynccontextmanager",
    "asynccontextmanager",
    // https://www.attrs.org/en/stable/api.html: each writes methods into the class it stands on.
    "attrs.define",
    "attrs.frozen",
    "attrs.mutable",
    "attr.define",
    "attr.frozen",
    "attr.mutable",
    "attr.s",
    "attr.attrs",
    "attr.dataclass",
    // https://docs.pydantic.dev/latest/concepts/dataclasses/
    "pydantic.dataclasses.dataclass",
];

/// The decorators that may register each function or class with a framework, by the first byte of
/// its name: its own, and those of each class that holds it. A framework calls what a decorator
/// such as `@app.get("/")` or `@hooks.register("x")` registers, and no reference names that call.
fn registering(node: Node<'_>, text: &str, found: &mut BTreeMap<usize, Vec<usize>>) {
    if let ("function_definition" | "class_definition", Some(name)) = (node.kind(), node.child_by_field_name("name")) {
        let held_by: Vec<usize> = ancestors(node)
            .filter(|holder| holder.kind() == "decorated_definition")
            .flat_map(children)
            .filter(|decorator| decorator.kind() == "decorator" && registers(decorator, text))
            .map(|decorator| decorator.start_byte())
            .collect();
        if !held_by.is_empty() {
            found.insert(name.start_byte(), held_by);
        }
    }
    for child in children(node) {
        registering(child, text, found);
    }
}

/// Whether a decorator may register what it decorates: any decorator but a transforming one or
/// the accessor of a property.
fn registers(decorator: &Node<'_>, text: &str) -> bool {
    let written = text
        .get(decorator.byte_range())
        .unwrap_or_default()
        .trim_start_matches('@');
    let name = written.split('(').next().unwrap_or_default().trim();
    let accessor = [".setter", ".getter", ".deleter"]
        .iter()
        .any(|suffix| name.ends_with(suffix));
    let name = in_full(name, *decorator, text);
    !accessor && !TRANSFORMING.contains(&name.as_str()) && !decorates_a_method_of_its_class(&name, decorator)
}

/// Whether a decorator of a class only wraps the method of it that `name=` gives, as Django's does
/// (<https://docs.djangoproject.com/en/6.0/topics/class-based-views/intro/#decorating-the-class>).
/// The string that names the method is judged where any string is.
fn decorates_a_method_of_its_class(name: &str, decorator: &Node<'_>) -> bool {
    let wraps = matches!(
        name,
        "method_decorator" | "django.utils.decorators.method_decorator"
    );
    wraps
        && decorator
            .parent()
            .and_then(|decorated| decorated.child_by_field_name("definition"))
            .is_some_and(|definition| definition.kind() == "class_definition")
}

/// A dotted name with the module that `import module as alias` gives its first part, so that
/// `t.overload` is `typing.overload`.
fn in_full(name: &str, at: Node<'_>, text: &str) -> String {
    let source = |node: Node<'_>, field| {
        node.child_by_field_name(field)
            .and_then(|part| text.get(part.byte_range()))
    };
    let module = name.split_once('.').and_then(|(alias, member)| {
        children(ancestors(at).last()?)
            .into_iter()
            .filter(|statement| statement.kind() == "import_statement")
            .flat_map(children)
            .find(|import| import.kind() == "aliased_import" && source(*import, "alias") == Some(alias))
            .and_then(|import| source(import, "name"))
            .map(|module| format!("{module}.{member}"))
    });
    module.unwrap_or_else(|| name.to_owned())
}

fn declarations(holder: Node<'_>, text: &str, scope: Scope) -> Vec<Item> {
    children(holder)
        .into_iter()
        .flat_map(|statement| declaration(statement, text, scope))
        .collect()
}

fn declaration(statement: Node<'_>, text: &str, scope: Scope) -> Vec<Item> {
    match statement.kind() {
        "function_definition" | "class_definition" => definition(statement, statement, text, scope)
            .into_iter()
            .collect(),
        "decorated_definition" => statement
            .child_by_field_name("definition")
            .and_then(|definition_node| definition(definition_node, statement, text, scope))
            .into_iter()
            .collect(),
        "expression_statement" => statement
            .named_child(0)
            .and_then(|expression| assignment(expression, text, scope))
            .into_iter()
            .collect(),
        "if_statement" | "try_statement" => conditional_declarations(statement, text, scope),
        _ => Vec::new(),
    }
}

/// Definitions and bindings in each branch of an `if` or a `try` at the surrounding scope.
fn conditional_declarations(statement: Node<'_>, text: &str, scope: Scope) -> Vec<Item> {
    children(statement)
        .into_iter()
        .flat_map(|child| match child.kind() {
            "block" => declarations(child, text, scope),
            "elif_clause" | "else_clause" | "except_clause" | "except_group_clause" | "finally_clause" => {
                conditional_declarations(child, text, scope)
            }
            _ => Vec::new(),
        })
        .collect()
}

/// A function or a class. `whole` is the statement that holds it: the decorated definition when
/// decorators stand before it, and the definition itself otherwise.
fn definition(node: Node<'_>, whole: Node<'_>, text: &str, scope: Scope) -> Option<Item> {
    let name = node.child_by_field_name("name")?;
    let body = node.child_by_field_name("body")?;
    let kind = match (node.kind(), scope) {
        ("class_definition", _) => SymbolKind::Class,
        (_, Scope::Class) => SymbolKind::Method,
        (_, Scope::Module) => SymbolKind::Function,
    };
    let members = match node.kind() {
        "class_definition" => declarations(body, text, Scope::Class),
        _ => Vec::new(),
    };
    Some(Item::from_bytes(
        text,
        name.byte_range(),
        kind,
        one_line(text, node.start_byte()..body.start_byte()),
        whole.byte_range(),
        members,
    ))
}

/// A name bound by an assignment at module level, or an attribute of a class.
fn assignment(node: Node<'_>, text: &str, scope: Scope) -> Option<Item> {
    if node.kind() != "assignment" {
        return None;
    }
    let left = node.child_by_field_name("left")?;
    if left.kind() != "identifier" {
        return None;
    }
    let kind = match scope {
        Scope::Module => SymbolKind::Variable,
        Scope::Class => SymbolKind::Property,
    };
    Some(Item::from_bytes(
        text,
        left.byte_range(),
        kind,
        one_line(text, left.byte_range()),
        node.byte_range(),
        Vec::new(),
    ))
}

#[cfg(test)]
mod tests;
