use std::collections::HashMap;
use std::sync::{Arc, LazyLock, OnceLock};

use code_contract::WorkspacePath;
use oxc::allocator::Allocator;
use oxc::ast::AstKind;
use oxc::ast::ast::{BindingIdentifier, BindingPattern, BindingProperty, ModuleExportName, PropertyKey};
use oxc::ast_visit::Visit;
use oxc::span::Span;
use oxc::syntax::module_record::{ExportExportName, ExportImportName, ImportImportName, ModuleRecord, NameSpan};

use super::declare::Declarations;
use super::names_all::AllNames;
use super::recent::Recent;
use super::{NameInFile, NamedImport, PropertyBinding, byte, is_rust, is_tagged, rust, source_type};

/// One file read once for many names: a question about every declaration of a workspace asks the
/// file about each name. A TypeScript parse borrows its arena, so it cannot be kept; its answers
/// for every name are, from one walk. The next question about a text of the same bytes finds them too.
#[derive(Default)]
pub(crate) struct Kept {
    rust: OnceLock<Option<Arc<RustNames>>>,
    script: OnceLock<Option<Arc<AllNames>>>,
}

type RustNames = HashMap<String, NameInFile>;

/// The sources of one large package. The names of a file take some ten times the bytes of its text.
const KEPT_BYTES: u64 = 8 * 1024 * 1024;

static SCRIPTS: LazyLock<Recent<WorkspacePath, Option<Arc<AllNames>>>> = LazyLock::new(|| Recent::within(KEPT_BYTES));
static RUST: LazyLock<Recent<(), Option<Arc<RustNames>>>> = LazyLock::new(|| Recent::within(KEPT_BYTES));

impl Kept {
    fn script(&self, text: &str, file: &WorkspacePath) -> Option<&AllNames> {
        self.script
            .get_or_init(|| {
                SCRIPTS.of(text, file.clone(), || {
                    AllNames::read(text, file).map(Arc::new)
                })
            })
            .as_deref()
    }

    pub(crate) fn forwarding(&self, text: &str, file: &WorkspacePath, name: &str) -> Option<&super::forwarding::Sites> {
        self.script(text, file)?.forwarding.sites(name)
    }

    /// Whether a file re-exports every name of some module (`export * from`): then a name that it
    /// does not spell may still come through it. `None`: the file could not be parsed. A Rust
    /// file has no such export.
    pub(crate) fn exports_all(&self, text: &str, file: &WorkspacePath) -> Option<bool> {
        if is_rust(file) || is_tagged(file) {
            return Some(false);
        }
        self.script(text, file).map(AllNames::exports_all)
    }

    /// Reads what the file says about `name`, parsing a Rust file only the first time.
    pub(crate) fn name_in_file(&self, text: &str, file: &WorkspacePath, name: &str) -> Option<NameInFile> {
        if is_tagged(file) {
            return super::tagged::name_in_file(text, file, name);
        }
        if !is_rust(file) {
            return self.script(text, file).map(|all| all.name_in_file(name));
        }
        let names = self
            .rust
            .get_or_init(|| {
                RUST.of(text, (), || {
                    Some(Arc::new(rust::names_in_tree(&rust::parse(text)?, text)))
                })
            })
            .as_ref()?;
        // A Rust file has no bindings and no imports to report, so the two sets are all there is.
        Some(
            names
                .get(name)
                .map_or_else(NameInFile::default, |found| NameInFile {
                    code: found.code.clone(),
                    declares: found.declares.clone(),
                    ..NameInFile::default()
                }),
        )
    }
}

/// Reads what the file says about `name`. `None`: the file could not be parsed.
pub(crate) fn name_in_file(text: &str, file: &WorkspacePath, name: &str) -> Option<NameInFile> {
    if is_tagged(file) {
        return super::tagged::name_in_file(text, file, name);
    }
    if is_rust(file) {
        return rust::name_in_file(text, name);
    }
    let allocator = Allocator::default();
    let parsed = super::module(&allocator, text, source_type(file))?;
    let mut names = Names { name, found: NameInFile { imports: imports(&parsed.record, text, name), ..NameInFile::default() } };
    names.visit_program(&parsed.program);
    let mut found = names.found;
    found.declares = Declarations::of(&parsed.program, name, &[])
        .into_iter()
        .map(|declared| declared.start)
        .filter(|start| found.bindings.iter().all(|binding| binding.key != *start))
        .collect();
    Some(found)
}

/// The bindings in Oxc's module record that name the symbol on either side of an alias.
fn imports(record: &ModuleRecord<'_>, text: &str, name: &str) -> Vec<NamedImport> {
    let imports = record.import_entries.iter().filter_map(|entry| {
        let local = &entry.local_name;
        let imported = match &entry.import_name {
            ImportImportName::Name(imported) => imported,
            _ => local,
        };
        (local.name == name || imported.name == name)
            .then(|| named_import(text, &entry.module_request, imported.span, local.span))
    });
    let reexports = record.indirect_export_entries.iter().filter_map(|entry| {
        let module = entry.module_request.as_ref()?;
        match (&entry.import_name, &entry.export_name) {
            (ExportImportName::Name(imported), ExportExportName::Name(exported))
                if imported.name == name || exported.name == name =>
            {
                Some(named_import(text, module, imported.span, exported.span))
            }
            (ExportImportName::All, ExportExportName::Name(_)) => Some(star_import(module)),
            _ => None,
        }
    });
    let stars = record.star_export_entries.iter().filter_map(|entry| {
        entry
            .module_request
            .as_ref()
            .map(|module| star_import(module))
    });
    imports.chain(reexports).chain(stars).collect()
}

pub(super) fn named_import(text: &str, module: &NameSpan<'_>, imported: Span, bound: Span) -> NamedImport {
    let name_start = |span: Span| {
        let start = byte(span.start);
        let quoted = matches!(text.as_bytes().get(start), Some(b'\'' | b'"'));
        start + usize::from(quoted)
    };
    NamedImport {
        specifier: module.name.as_str().to_owned(),
        source: byte(module.span.start) + 1,
        end: byte(module.span.end) - 1,
        names: [name_start(imported), name_start(bound)],
        star: false,
    }
}

pub(super) fn star_import(module: &NameSpan<'_>) -> NamedImport {
    let source = byte(module.span.start) + 1;
    NamedImport {
        specifier: module.name.as_str().to_owned(),
        source,
        end: byte(module.span.end) - 1,
        names: [source; 2],
        star: true,
    }
}

impl NameInFile {
    pub(super) fn record(&mut self, name: &str, span: Span) {
        let at = byte(span.start)..byte(span.end);
        if self.code.insert(at.start) && at.len() != name.len() {
            self.escaped.push(at);
        }
    }
}

/// Ordinary names are visited as identifiers. Quoted module names instead
/// need the decoded literal and the source span inside its quotes.
pub(super) fn visit_export_name<'a, 's>(
    visitor: &mut impl Visit<'a>,
    name: &'s ModuleExportName<'a>,
) -> Option<(&'s str, Span)> {
    oxc::ast_visit::walk::walk_module_export_name(visitor, name);
    let ModuleExportName::StringLiteral(value) = name else {
        return None;
    };
    Some((
        value.value.as_str()?,
        Span::new(value.span.start + 1, value.span.end - 1),
    ))
}

struct Names<'n> {
    name: &'n str,
    found: NameInFile,
}

impl<'a> Visit<'a> for Names<'_> {
    fn enter_node(&mut self, kind: AstKind<'a>) {
        if let Some((_, span)) = identifier_of(kind).filter(|(name, _)| *name == self.name) {
            self.found.record(self.name, span);
        }
    }

    fn visit_module_export_name(&mut self, it: &ModuleExportName<'a>) {
        if let Some((_, span)) = visit_export_name(self, it).filter(|(name, _)| *name == self.name) {
            self.found.record(self.name, span);
        }
    }

    fn visit_binding_property(&mut self, property: &BindingProperty<'a>) {
        if let Some((key, binding)) = property_binding(property).filter(|(key, _)| *key == self.name) {
            let _ = key;
            self.found.bindings.push(binding);
        }
        oxc::ast_visit::walk::walk_binding_property(self, property);
    }
}

/// A named code site: an identifier, binding, JSX name or statically computed member key.
pub(super) fn identifier_of(kind: AstKind<'_>) -> Option<(&str, Span)> {
    match kind {
        AstKind::IdentifierName(it) => Some((it.name.as_str(), it.span)),
        AstKind::IdentifierReference(it) => Some((it.name.as_str(), it.span)),
        AstKind::BindingIdentifier(it) => Some((it.name.as_str(), it.span)),
        AstKind::JSXIdentifier(it) => Some((it.name.as_str(), it.span)),
        AstKind::ComputedMemberExpression(it) => it.static_property_info().and_then(|(span, name)| {
            name.as_str()
                .map(|name| (name, Span::new(span.start + 1, span.end - 1)))
        }),
        _ => None,
    }
}

/// The property that a destructuring takes out of an object, with its local name:
/// `name` in `{ name }` and `{ name: other }`.
pub(super) fn property_binding<'a>(property: &BindingProperty<'a>) -> Option<(&'a str, PropertyBinding)> {
    if property.key.is_computed() {
        return None;
    }
    let PropertyKey::StaticIdentifier(key) = &property.key else {
        return None;
    };
    let local = bound_name(&property.value)?;
    Some((
        key.name.as_str(),
        PropertyBinding { key: byte(key.span.start), start: byte(local.span.start), end: byte(local.span.end) },
    ))
}

/// The one name that a pattern binds: `other` in `other` and in `other = 1`. A nested pattern
/// binds several names or none, so it has no one name.
fn bound_name<'p, 'a>(pattern: &'p BindingPattern<'a>) -> Option<&'p BindingIdentifier<'a>> {
    match pattern {
        BindingPattern::BindingIdentifier(id) => Some(id),
        BindingPattern::AssignmentPattern(with_default) => match &with_default.left {
            BindingPattern::BindingIdentifier(id) => Some(id),
            _ => None,
        },
        _ => None,
    }
}
