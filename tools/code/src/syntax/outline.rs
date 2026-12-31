//! The outline of one file, read from its syntax tree: each declaration outside the bodies of
//! functions, with its kind, whether the file exports it, its head and its extent; the names
//! that the file imports; and the names that it exports from other modules.
//!
//! A place is a range of bytes; `workspace` turns it into a position.

use std::collections::{BTreeMap, HashSet};
use std::ops::Range;
use std::path::Path;
use std::sync::{Arc, LazyLock};

use code_contract::{DeclarationSources, FactSource, LanguageName, SymbolKind, SyntaxReason, WorkspacePath};
use oxc::allocator::Allocator;
use oxc::ast::ast::{Program, Statement};
use oxc::span::SourceType;

use super::embedded;
use super::formats::SqlDialect;
use super::recent::Recent;

/// One declaration of the file.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Item {
    pub name: String,
    /// The bytes of the name, where it is declared.
    pub start: usize,
    pub end: usize,
    pub kind: SymbolKind,
    pub exported: bool,
    /// The head of the declaration, on one line: from its first byte to its body.
    pub head: String,
    pub detail: Option<String>,
    /// The bytes of the whole declaration, from its `export` if it has one.
    pub node: (usize, usize),
    pub members: Vec<Self>,
    pub tags: Vec<String>,
    pub sources: Option<DeclarationSources>,
}

/// One name that an import statement binds.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Import {
    pub local: String,
    pub start: usize,
    pub end: usize,
    /// The exported name, when it is not the local name: `default`, `*`, or the name before `as`.
    pub imported: Option<String>,
    pub from: String,
    pub type_only: bool,
}

/// One name that the file exports from another module.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ReExport {
    pub name: String,
    pub original: String,
    pub start: usize,
    pub end: usize,
    pub from: String,
    pub sources: Option<code_contract::ReExportSources>,
}

#[derive(Debug, Default)]
pub(crate) struct Outline {
    pub items: Vec<Item>,
    pub imports: Vec<Import>,
    pub re_exports: Vec<ReExport>,
    /// The names of the file that it exports under another one, with that one: `default`, `=` for
    /// `export = name`, or the name after `as`.
    pub renamed: Vec<(String, String)>,
    /// The templates of a TypeScript or JavaScript file that hold SQL, with what was read of them.
    pub regions: Vec<embedded::Region>,
    /// The parts of the text that the reader does not read, each with the reason.
    pub unread: Vec<Unread>,
    /// Declaration-name byte offsets and the decorator byte offsets that can expose them.
    pub decorators: BTreeMap<usize, Vec<usize>>,
    /// How each decorator or annotation of `decorators` is written, by its first byte.
    pub marks: BTreeMap<usize, Mark>,
    /// The supertypes of each class or interface that has any, by the first byte of its name: the
    /// module that each was imported from, or `None` where the reader did not place it.
    pub heritage: BTreeMap<usize, Vec<Option<String>>>,
    /// The names after `extends` and `implements` of each class or interface of TypeScript, by the
    /// first byte of its own name. An expression there, such as a call, has none.
    pub bases: BTreeMap<usize, Vec<Range<usize>>>,
}

/// Where a decorator or annotation stands.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Site {
    /// Before a class, an interface or another type.
    Type,
    /// Before a member of a type, or a parameter of one.
    Member,
}

/// One decorator or annotation as the text writes it: what it names, and whether its first
/// argument is a string literal. A name that is not one identifier (a call, a member of a
/// namespace) has none.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Mark {
    pub site: Site,
    pub name: Option<String>,
    /// The module that the name was imported from, when the reader resolved it.
    pub module: Option<String>,
    pub literal: bool,
}

/// A part of a text that its reader does not read.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Unread {
    pub at: Range<usize>,
    pub reason: String,
}

impl Outline {
    /// Reads again, in the SQL dialect that the project declares, each template that declared none.
    /// The project's dialect is looked up only when a template waits for one.
    pub(crate) fn read_sql_in(&mut self, text: &str, project: impl FnOnce() -> Option<SqlDialect>) {
        if !self.regions.iter().any(embedded::Region::awaits_dialect) {
            return;
        }
        if let Some(dialect) = project() {
            for region in &mut self.regions {
                region.read_in(text, dialect);
            }
        }
    }

    /// Every item at any depth, holders before their members, with the names of its holders.
    pub(crate) fn walk(&self) -> Vec<(Vec<&str>, &Item)> {
        fn down<'i>(items: &'i [Item], holders: &[&'i str], into: &mut Vec<(Vec<&'i str>, &'i Item)>) {
            for item in items {
                let mut name = holders.to_vec();
                name.push(item.name.as_str());
                into.push((name.clone(), item));
                down(&item.members, &name, into);
            }
        }
        let mut found = Vec::new();
        down(&self.items, &[], &mut found);
        found
    }
}

/// The outlines of the sources of a few large workspaces. One takes less than its text.
const KEPT_BYTES: u64 = 64 * 1024 * 1024;

/// The outline of a file, kept while a text of the same bytes is asked for again. A search by name
/// reads it for every file that spells the name. `None`: the file could not be parsed.
pub(crate) fn kept(text: &str, file: &WorkspacePath) -> Option<Arc<Outline>> {
    static OUTLINES: LazyLock<Recent<WorkspacePath, Option<Arc<Outline>>>> = LazyLock::new(|| Recent::within(KEPT_BYTES));
    OUTLINES.of(text, file.clone(), || outline(text, file).map(Arc::new))
}

/// The outline of a file. `None`: the file could not be parsed.
pub(crate) fn outline(text: &str, file: &WorkspacePath) -> Option<Outline> {
    match language::of(Path::new(file.as_str())) {
        Some(LanguageName::Bash) => bash::outline(text),
        Some(LanguageName::Rust) => super::rust::outline::outline(text),
        Some(language) if super::tagged::Grammar::of(language).is_some() => tree_outline(language, text),
        _ => script(text, source_type(file)),
    }
}

/// The outline of a language that a tree-sitter grammar reads: Python by its own walk, the others
/// through their tags query.
pub(super) fn tree_outline(language: LanguageName, text: &str) -> Option<Outline> {
    match super::tagged::Grammar::of(language)? {
        super::tagged::Grammar::Python => python::outline(text),
        grammar => super::tagged::outline(text, grammar),
    }
}

pub(super) fn script(text: &str, source_type: SourceType) -> Option<Outline> {
    let allocator = Allocator::default();
    let parsed = Parser::new(&allocator, text, source_type).parse();
    if parsed.fatal_error {
        return None;
    }
    Some(from_program(text, &parsed.program, true))
}

/// A probe resolves `CommonJS` assignments semantically, including nested writes.
/// Ordinary outlines show their top-level assignments as declarations.
pub(super) fn from_program(text: &str, program: &Program<'_>, assignments: bool) -> Outline {
    let mut reader = Reader { text, outline: Outline::default(), exported_names: HashSet::new() };
    let mut items = Vec::new();
    let statements = program
        .body
        .iter()
        .filter(|statement| assignments || !matches!(statement, Statement::ExpressionStatement(_)));
    for statement in statements {
        reader.statement(statement, &mut items);
    }
    for item in &mut items {
        if reader.exported_names.contains(item.name.as_str()) {
            mark_exported(item);
        }
    }
    reader.outline.items = items;
    reader.outline.regions = embedded::regions(program, text);
    reader.outline
}

fn mark_exported(item: &mut Item) {
    item.exported = true;
    for member in &mut item.members {
        mark_exported(member);
    }
}

struct Reader<'t> {
    text: &'t str,
    outline: Outline,
    /// The names of `export { name }` without a module: the file exports its own declarations.
    exported_names: HashSet<String>,
}

mod declarations;
mod head;
mod items;
mod members;
mod named;
mod read;
mod shape;

use super::{Parser, bash, byte, language, python, source_type};
use head::{Bindings, head, static_key};
pub(super) use read::{Assigned, assigned};
use shape::{Shape, method_kind, property_shape, signature_kind};

#[cfg(test)]
mod tests;

impl Item {
    /// A declaration whose name and whole declaration are byte ranges of `text`; `members` are
    /// its members in order of position.
    pub(crate) fn from_bytes(
        text: &str,
        name: Range<usize>,
        kind: SymbolKind,
        head: String,
        node: Range<usize>,
        members: Vec<Self>,
    ) -> Self {
        Self {
            name: text[name.clone()].to_owned(),
            start: name.start,
            end: name.end,
            kind,
            exported: false,
            head,
            detail: None,
            node: (node.start, node.end),
            members,
            tags: Vec::new(),
            sources: None,
        }
    }
}

pub(crate) const fn syntax_source(reason: SyntaxReason) -> FactSource {
    FactSource::Syntax { reason }
}
