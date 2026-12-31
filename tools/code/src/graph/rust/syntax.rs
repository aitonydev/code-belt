//! Rust module and use sites read from the grammar: each file lists its scopes, the modules it
//! declares and the imports that name other items.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::sync::{Arc, LazyLock};

use code_contract::ModuleEdgeKind;
use tree_sitter::{Node, Parser, Tree};

use super::launches::launched;
use crate::syntax::recent::Recent;
use crate::syntax::rust::macros::{self, Items};
pub(super) use crate::syntax::rust::uses::word;
use crate::syntax::rust::uses::{parts, uses};

#[derive(Clone)]
pub(super) struct Import {
    pub path: Vec<String>,
    pub range: Range<usize>,
    pub kind: ModuleEdgeKind,
    pub local: Option<String>,
    /// `use path::*`: every name of the module at `path` is a name of the importing module.
    pub glob: bool,
}

pub(super) struct Module {
    pub name: String,
    pub range: Range<usize>,
    pub explicit_path: Option<String>,
}

#[derive(Default)]
pub(super) struct Scope {
    pub path: Vec<String>,
    pub imports: Vec<Import>,
    pub modules: Vec<Module>,
    pub names: BTreeSet<String>,
    /// A path that names an item in full, such as `crate::grounding::code::render`, in code or a
    /// type. It refers to the module that declares the item, with or without a `use`.
    pub references: Vec<Import>,
    /// Each macro that the file defines above this point, with the items its rules make, or nothing
    /// when a rule could add a source file.
    macros: BTreeMap<String, Option<Items>>,
}

#[derive(Default)]
pub(super) struct RustFile {
    pub scopes: Vec<Scope>,
    pub has_tests: bool,
    /// The file includes code from another file with `include!`, which no module edge records.
    pub(super) includes: Vec<Range<usize>>,
    pub(super) expansion_sites: Vec<ExpansionSite>,
    /// Each binary that the file starts, with the place of its name.
    pub(super) launches: Vec<(String, Range<usize>)>,
}

/// A macro call that may add items, and the path of the inline module that holds it.
#[derive(Clone)]
pub(super) struct ExpansionSite {
    pub range: Range<usize>,
    pub scope: Vec<String>,
}

/// The sources of a few large workspaces. What is kept of a file is smaller than its text.
const KEPT_BYTES: u64 = 64 * 1024 * 1024;

impl RustFile {
    /// What the text declares and imports, kept while a text of the same bytes is asked for again:
    /// the worktrees of one repository share most of their files. `None`: it does not parse.
    pub(super) fn of(text: &str) -> Option<Arc<Self>> {
        static FILES: LazyLock<Recent<(), Option<Arc<RustFile>>>> = LazyLock::new(|| Recent::within(KEPT_BYTES));
        FILES.of(text, (), || Self::read(text).map(Arc::new))
    }

    pub(super) fn read(text: &str) -> Option<Self> {
        let tree = tree(text)?;
        let mut file = Self { launches: launched(text), ..Self::default() };
        let mut scope = Scope::default();
        file.walk(tree.root_node(), text, &mut scope);
        file.scopes.push(scope);
        Some(file)
    }

    fn walk(&mut self, node: Node<'_>, text: &str, scope: &mut Scope) {
        match node.kind() {
            "mod_item" => self.module(node, text, scope),
            "use_declaration" => scope.read_use(node, text),
            "macro_definition" | "macro_invocation" => self.expansion(node, text, scope),
            "attribute_item" => self.has_tests |= test_attribute(node, text),
            _ => {
                scope.read_path(node, text);
                scope.names.extend(declared_name(node, text));
                let mut cursor = node.walk();
                for child in node.named_children(&mut cursor) {
                    self.walk(child, text, scope);
                }
            }
        }
    }

    /// What a macro adds to this file, or its place when that is not known.
    fn expansion(&mut self, node: Node<'_>, text: &str, scope: &mut Scope) {
        self.includes
            .extend((invoked_name(node, text).as_deref() == Some("include")).then(|| node.byte_range()));
        if let Some(items) = scope.read_macro(node, text) {
            self.has_tests |= items.tests;
            scope.names.extend(items.names);
        } else {
            self.expansion_sites
                .push(ExpansionSite { range: node.byte_range(), scope: scope.path.clone() });
        }
    }

    fn module(&mut self, node: Node<'_>, text: &str, scope: &mut Scope) {
        let Some(name) = node.child_by_field_name("name") else {
            return;
        };
        let spelled = word(name, text);
        if let Some(body) = node.child_by_field_name("body") {
            let mut path = scope.path.clone();
            path.push(spelled);
            let mut child = Scope { path, macros: scope.macros.clone(), ..Scope::default() };
            self.walk(body, text, &mut child);
            self.scopes.push(child);
        } else {
            scope
                .modules
                .push(Module { name: spelled, range: name.byte_range(), explicit_path: path_attribute(node, text) });
        }
    }
}

impl Scope {
    /// The items that this macro adds to the module, or nothing when it could add a source file. A
    /// definition adds its own name, and a macro inside a function adds no module item.
    fn read_macro(&mut self, node: Node<'_>, text: &str) -> Option<Items> {
        if !in_module(node) {
            return Some(Items::default());
        }
        let source = node.utf8_text(text.as_bytes()).ok()?;
        if node.kind() == "macro_definition" {
            let name = declared_name(node, text)?;
            let items = macros::items(source, &|called| called == name || self.is_settled(called));
            self.names.insert(name.clone());
            self.macros.insert(name, items);
            return Some(Items::default());
        }
        self.names.extend(invocation_names(node, text));
        let written = macros::items(source, &|called| self.is_settled(called))?;
        let defined = invoked_name(node, text).and_then(|name| self.macros.get(&name)?.as_ref());
        Some(defined.map_or_else(|| written.clone(), |defined| written.clone().with(defined)))
    }

    /// Whether a macro called by `name` alone adds no source file. The file's own macro stands
    /// before one of the standard library.
    fn is_settled(&self, name: &str) -> bool {
        self.macros.get(name).map_or_else(
            || !self.names.contains(name) && !self.imported(name) && macros::NO_SOURCE.contains(&name),
            Option::is_some,
        )
    }

    fn imported(&self, name: &str) -> bool {
        self.imports
            .iter()
            .any(|import| import.local.as_deref() == Some(name))
    }

    fn read_use(&mut self, node: Node<'_>, text: &str) {
        let Some(argument) = node.child_by_field_name("argument") else {
            return;
        };
        let kind = if node
            .named_child(0)
            .is_some_and(|child| child.kind() == "visibility_modifier")
        {
            ModuleEdgeKind::ReExport
        } else {
            ModuleEdgeKind::Import
        };
        self.imports
            .extend(uses(argument, text).into_iter().map(|found| Import {
                path: found.path,
                range: found.range,
                kind,
                local: found.local,
                glob: found.glob,
            }));
    }

    /// Records a path in code or in a type that names an item in full. The prefixes of a longer
    /// path are not recorded on their own: the longest path names the item.
    fn read_path(&mut self, node: Node<'_>, text: &str) {
        if !matches!(node.kind(), "scoped_identifier" | "scoped_type_identifier") || is_prefix(node) {
            return;
        }
        let path = parts(Some(node), text);
        if path.iter().all(|part| plain(part)) {
            self.references.push(Import {
                path,
                range: node.byte_range(),
                kind: ModuleEdgeKind::Import,
                local: None,
                glob: false,
            });
        }
    }
}

pub(crate) fn tree(text: &str) -> Option<Tree> {
    let mut parser = Parser::new();
    parser
        .set_language(&tree_sitter_rust::LANGUAGE.into())
        .ok()?;
    parser
        .parse(text, None)
        .filter(|tree| !tree.root_node().has_error())
}

/// The macro that an invocation calls, when the invocation names it by one identifier.
fn invoked_name(node: Node<'_>, text: &str) -> Option<String> {
    if node.kind() != "macro_invocation" {
        return None;
    }
    let name = node.child_by_field_name("macro")?;
    (name.kind() == "identifier").then(|| word(name, text))
}

/// The names that an item-level invocation declares: the identifiers of its arguments. A macro
/// that takes a list of names, such as one that declares a type for each name, makes items of
/// them in the module of the invocation, whichever file defines the macro.
fn invocation_names(node: Node<'_>, text: &str) -> Vec<String> {
    let mut cursor = node.walk();
    let Some(arguments) = node
        .named_children(&mut cursor)
        .find(|child| child.kind() == "token_tree")
    else {
        return Vec::new();
    };
    let mut names = Vec::new();
    let mut pending = vec![arguments];
    while let Some(current) = pending.pop() {
        if current.kind() == "identifier" {
            names.push(word(current, text));
        }
        let mut children = current.walk();
        pending.extend(current.named_children(&mut children));
    }
    names
}

fn declared_name(node: Node<'_>, text: &str) -> Option<String> {
    let name = node.child_by_field_name("name")?;
    in_module(node).then(|| word(name, text))
}

fn in_module(node: Node<'_>) -> bool {
    let parent = node.parent().and_then(|parent| {
        if parent.kind() == "expression_statement" {
            parent.parent()
        } else {
            Some(parent)
        }
    });
    parent.is_some_and(|parent| {
        parent.kind() == "source_file"
            || parent
                .parent()
                .is_some_and(|outer| outer.kind() == "mod_item")
    })
}

fn path_attribute(node: Node<'_>, text: &str) -> Option<String> {
    std::iter::successors(node.prev_named_sibling(), Node::prev_named_sibling)
        .take_while(|previous| previous.kind() == "attribute_item")
        .filter_map(|previous| previous.named_child(0))
        .find_map(|attribute| {
            if word(attribute.named_child(0)?, text) != "path" {
                return None;
            }
            let value = attribute.child_by_field_name("value")?;
            let literal = value.utf8_text(text.as_bytes()).ok()?;
            literal
                .strip_prefix('"')?
                .strip_suffix('"')
                .map(str::to_owned)
        })
}

fn test_attribute(node: Node<'_>, text: &str) -> bool {
    node.named_child(0)
        .and_then(|attribute| attribute.named_child(0))
        .and_then(|name| parts(Some(name), text).pop())
        .is_some_and(|name| name == "test")
}

fn is_prefix(node: Node<'_>) -> bool {
    node.parent().is_some_and(|parent| {
        matches!(
            parent.kind(),
            "scoped_identifier" | "scoped_type_identifier"
        ) && parent.child_by_field_name("path") == Some(node)
    })
}

/// A plain name: a segment with generics or a qualified form is not one.
fn plain(part: &str) -> bool {
    !part.is_empty() && part.chars().all(|c| c.is_alphanumeric() || c == '_')
}
