//! One TypeScript or JavaScript file parsed once, for every name that it spells. A question about
//! every declaration of a workspace asks the file about each name; reading the answers of all
//! names in one walk replaces a parse for each name.

use std::borrow::Cow;
use std::collections::HashMap;
use std::path::Path;

use code_contract::WorkspacePath;
use oxc::allocator::Allocator;
use oxc::ast::AstKind;
use oxc::ast::ast::{BindingProperty, ModuleExportName, RegExpLiteral, StringLiteral, VariableDeclaration};
use oxc::ast_visit::Visit;
use oxc::parser::Parser;
use oxc::syntax::module_record::{ExportExportName, ExportImportName, ImportImportName, ModuleRecord};

use super::declare::Declarations;
use super::names::{identifier_of, named_import, property_binding, star_import, visit_export_name};
use super::{NameInFile, NamedImport, source_type};

/// What a file says about each name that it spells, and the re-exports that name no one name.
pub(super) struct AllNames {
    pub(super) forwarding: super::forwarding::Index,
    names: HashMap<String, NameInFile>,
    /// The re-exports that name this name, with the place of the entry in the module record.
    reexports: HashMap<String, Vec<(usize, NamedImport)>>,
    /// `export * as ns from`: every name may come through it.
    star_namespaces: Vec<(usize, NamedImport)>,
    /// `export * from`: every name may come through it.
    stars: Vec<NamedImport>,
}

impl AllNames {
    /// `None`: the file could not be parsed.
    pub(super) fn read(text: &str, file: &WorkspacePath) -> Option<Self> {
        let allocator = Allocator::default();
        let parsed = super::module(&allocator, text, source_type(file))?;
        let mut walk = Walk::default();
        walk.visit_program(&parsed.program);
        let mut all = Self {
            names: walk.names,
            forwarding: walk.forwarding,
            reexports: HashMap::new(),
            star_namespaces: Vec::new(),
            stars: Vec::new(),
        };
        all.read_module(&parsed.record, text);
        for (name, declared) in Declarations::all(&parsed.program) {
            let found = all.names.entry(name).or_default();
            if found.bindings.iter().all(|b| b.key != declared.start) {
                found.declares.insert(declared.start);
            }
        }
        Some(all)
    }

    fn read_module(&mut self, record: &ModuleRecord<'_>, text: &str) {
        self.read_imports(record, text);
        self.read_reexports(record, text);
        for entry in &record.star_export_entries {
            if let Some(module) = entry.module_request.as_ref() {
                self.stars.push(star_import(module));
            }
        }
    }

    fn read_imports(&mut self, record: &ModuleRecord<'_>, text: &str) {
        for entry in &record.import_entries {
            let local = &entry.local_name;
            let imported = match &entry.import_name {
                ImportImportName::Name(imported) => imported,
                _ => local,
            };
            let import = || named_import(text, &entry.module_request, imported.span, local.span);
            for name in distinct(local.name.as_str(), imported.name.as_str()) {
                self.names
                    .entry(name.to_owned())
                    .or_default()
                    .imports
                    .push(import());
            }
        }
    }

    fn read_reexports(&mut self, record: &ModuleRecord<'_>, text: &str) {
        let with_module = record
            .indirect_export_entries
            .iter()
            .enumerate()
            .filter_map(|(at, entry)| Some((at, entry, entry.module_request.as_ref()?)));
        for (at, entry, module) in with_module {
            if let (ExportImportName::Name(imported), ExportExportName::Name(exported)) =
                (&entry.import_name, &entry.export_name)
            {
                let import = named_import(text, module, imported.span, exported.span);
                self.add_reexport(
                    at,
                    [imported.name.as_str(), exported.name.as_str()],
                    &import,
                );
            } else if let (ExportImportName::All, ExportExportName::Name(_)) = (&entry.import_name, &entry.export_name) {
                self.star_namespaces.push((at, star_import(module)));
            }
        }
    }

    /// A re-export that names `names`, once for each distinct spelling.
    fn add_reexport(&mut self, at: usize, names: [&str; 2], import: &NamedImport) {
        for name in distinct(names[0], names[1]) {
            self.reexports
                .entry(name.to_owned())
                .or_default()
                .push((at, import.clone()));
        }
    }

    /// Whether the file re-exports every name of some module, so that a name it does not spell may
    /// still come through it.
    pub(super) const fn exports_all(&self) -> bool {
        !self.stars.is_empty() || !self.star_namespaces.is_empty()
    }

    /// What the file says about `name`: what the parse for that name alone would have said.
    pub(super) fn name_in_file(&self, name: &str) -> NameInFile {
        let mut found = self
            .names
            .get(name)
            .map_or_else(NameInFile::default, |known| NameInFile {
                code: known.code.clone(),
                escaped: known.escaped.clone(),
                bindings: known.bindings.clone(),
                declares: known.declares.clone(),
                imports: known.imports.clone(),
            });
        let named = self.reexports.get(name).into_iter().flatten();
        let mut reexports: Vec<_> = named.chain(&self.star_namespaces).collect();
        reexports.sort_by_key(|(at, _)| *at);
        found
            .imports
            .extend(reexports.into_iter().map(|(_, import)| import.clone()));
        found.imports.extend(self.stars.iter().cloned());
        found
    }
}

/// The two spellings of an alias, once when they are one.
fn distinct<'n>(first: &'n str, second: &'n str) -> impl Iterator<Item = &'n str> {
    std::iter::once(first).chain((first != second).then_some(second))
}

#[derive(Default)]
struct Walk {
    names: HashMap<String, NameInFile>,
    forwarding: super::forwarding::Index,
}

impl Walk {
    fn found(&mut self, name: &str) -> &mut NameInFile {
        self.names.entry(name.to_owned()).or_default()
    }
}

impl<'a> Visit<'a> for Walk {
    fn enter_node(&mut self, kind: AstKind<'a>) {
        self.forwarding.observe(kind);
        if let Some((name, span)) = identifier_of(kind) {
            self.found(name).record(name, span);
        }
    }

    fn visit_variable_declaration(&mut self, decl: &VariableDeclaration<'a>) {
        if decl.kind.is_const() {
            for item in &decl.declarations {
                self.forwarding.constant(item);
            }
        }
        oxc::ast_visit::walk::walk_variable_declaration(self, decl);
    }

    fn visit_module_export_name(&mut self, it: &ModuleExportName<'a>) {
        if let Some((name, span)) = visit_export_name(self, it) {
            self.found(name).record(name, span);
        }
    }

    fn visit_binding_property(&mut self, property: &BindingProperty<'a>) {
        if let Some((key, binding)) = property_binding(property) {
            self.found(key).bindings.push(binding);
        }
        oxc::ast_visit::walk::walk_binding_property(self, property);
    }
}

/// The starts of literals whose escaped spelling could name the target.
pub(crate) fn escaped_literals(file: &WorkspacePath, text: &str, name: &str) -> Vec<usize> {
    if !text.contains('\\') || !super::spelling::unescaped(text).contains(name) {
        return Vec::new();
    }
    let Some(text) = script_projection(file, text) else {
        return vec![0];
    };
    let allocator = Allocator::default();
    let parsed = Parser::new(&allocator, &text, source_type(file)).parse();
    if !parsed.diagnostics.is_empty() {
        return vec![0];
    }
    let mut regexes = Literals { name, starts: Vec::new() };
    regexes.visit_program(&parsed.program);
    regexes.starts
}

/// Keep component offsets in source coordinates. An unsupported boundary leaves a gap.
fn script_projection<'a>(file: &WorkspacePath, text: &'a str) -> Option<Cow<'a, str>> {
    match Path::new(file.as_str())
        .extension()
        .and_then(|ext| ext.to_str())
    {
        Some("svelte") => super::svelte_script::projection(text).ok().map(Cow::Owned),
        Some("vue") => super::vue_script::projection(text)
            .ok()
            .map(|script| Cow::Owned(script.text)),
        Some("astro") => None,
        _ => Some(Cow::Borrowed(text)),
    }
}

struct Literals<'n> {
    name: &'n str,
    starts: Vec<usize>,
}

impl<'a> Visit<'a> for Literals<'_> {
    fn visit_string_literal(&mut self, literal: &StringLiteral<'a>) {
        if literal.value.contains(self.name) && literal.raw.is_some_and(|raw| !raw.contains(self.name)) {
            self.starts.push(super::byte(literal.span.start));
        }
    }

    fn visit_reg_exp_literal(&mut self, literal: &RegExpLiteral<'a>) {
        let pattern = literal.regex.pattern.text.as_str();
        if pattern.contains('\\') && super::spelling::unescaped(pattern).contains(self.name) {
            self.starts.push(super::byte(literal.span.start));
        }
    }
}
