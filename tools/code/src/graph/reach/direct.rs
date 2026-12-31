//! Direct symbol reach consumes compiler bindings. Module resolution is still
//! relevant where an unresolved request can carry one of those bindings.
//! Never apply this projection to provider, test or convention gaps.

use std::collections::{BTreeSet, HashSet};
use std::path::Path;

mod confined;
#[cfg(test)]
mod tests;

use crate::syntax::{module, source_type, spelling};
use code_contract::{ChangeSet, Gap, Reach, ReachDepth, WorkspacePath};
use oxc::allocator::Allocator;
use oxc::ast::{
    AstKind,
    ast::{
        BindingPattern, ExportDefaultDeclarationKind, Expression, PropertyKey, Statement, StaticMemberExpression,
        VariableDeclarator,
    },
};
use oxc::ast_visit::{Visit, walk};
use oxc::syntax::module_record::{ExportExportName, ExportImportName, ImportImportName, ModuleRecord};

use crate::provider::Language;
use crate::workspace::Sources;

pub(super) fn scope(root: &Path, request: &Reach, affected: &BTreeSet<&WorkspacePath>, sources: &Sources, gaps: &mut Vec<Gap>) {
    let (ChangeSet::Symbol { file, name, .. }, ReachDepth::Direct) = (&request.change, request.depth) else {
        return;
    };
    let Some(last) = name.parts().last() else {
        return;
    };
    let language = Language::of(Path::new(file.as_str()));
    let script = language == Some(Language::TypeScript);
    // The compiler of the target's language binds its direct uses, so a file of that language
    // that no module reader reads hides none of them.
    gaps.retain(|gap| !matches!(gap, Gap::UnreadLanguage { file, .. } if Language::of(Path::new(file.as_str())) == language));
    let exposed = if script {
        exported_names(affected, sources, last)
    } else {
        Some(BTreeSet::from([last.to_owned()]))
    };
    let Some(exposed) = exposed else {
        return;
    };
    if confined::confined(file, sources, last) {
        confined::keep_own(gaps, file);
    }
    gaps.retain(|gap| match gap {
        // A TypeScript re-export can carry a name that its file never spells; Oxc reads it.
        Gap::UnresolvedImport { file, specifier, .. } if script => sources.get(file).is_none_or(|(language, text)| {
            *language != Language::TypeScript
                || may_bind(file, text, specifier, &exposed) && may_reach(file, text, specifier, &exposed)
        }),
        // Otherwise the compiler owns the binding, and an unread file or an unresolved path of
        // the module reader reaches the target only in a file that spells it.
        Gap::UnreadLanguage { file, .. } | Gap::UnresolvedImport { file, .. } => may_spell_in(root, file, &exposed),
        // A file that no reader can parse matters only if it spells the target or re-exports
        // every name of a module.
        Gap::UnparsedFile { file, .. } => {
            may_spell_in(root, file, &exposed)
                || crate::workspace::text(root, file).map_or(true, |text| crate::workspace::may_export_all(&text))
        }
        _ => true,
    });
}

/// Whether the file could spell one of the names. A file that cannot be read keeps its gap.
fn may_spell_in(root: &Path, file: &WorkspacePath, names: &BTreeSet<String>) -> bool {
    crate::workspace::text(root, file).map_or(true, |text| {
        spelling::may_spell(
            Path::new(file.as_str()),
            &text,
            names.iter().map(String::as_str),
        )
    })
}

fn exported_names(affected: &BTreeSet<&WorkspacePath>, sources: &Sources, last: &str) -> Option<BTreeSet<String>> {
    let mut exposed = BTreeSet::from([last.to_owned()]);
    for file in affected {
        let (_, text) = sources.get(*file)?;
        let allocator = Allocator::default();
        let parsed = module(&allocator, text, source_type(file))?;
        record_aliases(&parsed.record, &mut exposed);
        if parsed.program.body.iter().any(default_binding) {
            exposed.insert("default".to_owned());
        }
    }
    Some(exposed)
}

fn default_binding(statement: &Statement<'_>) -> bool {
    matches!(statement, Statement::ExportDefaultDeclaration(export)
        if !matches!(export.declaration, ExportDefaultDeclarationKind::ObjectExpression(_)))
}

// A compiler witness may rename the binding before another module imports it.
// Over-approximate aliases across affected files, including default exports.
fn record_aliases(record: &ModuleRecord<'_>, exposed: &mut BTreeSet<String>) {
    for export in record
        .local_export_entries
        .iter()
        .chain(&record.indirect_export_entries)
    {
        let original = match &export.import_name {
            ExportImportName::Name(name) => Some(name.name),
            _ => export.local_name.name(),
        };
        if let ExportExportName::Name(name) = &export.export_name
            && original != Some(name.name)
        {
            exposed.insert(name.name.to_string());
        }
    }
}

fn may_bind(file: &WorkspacePath, text: &str, specifier: &str, names: &BTreeSet<String>) -> bool {
    let allocator = Allocator::default();
    let Some(parsed) = module(&allocator, text, source_type(file)).filter(|parsed| parsed.clean) else {
        return true;
    };
    let mut projection = Projection { names, selected: HashSet::new(), opaque: false };
    projection.visit_program(&parsed.program);
    if projection.opaque {
        return true;
    }
    let record = &parsed.record;
    let mut imported = record
        .import_entries
        .iter()
        .filter(|entry| ait_core::redact::redact(entry.module_request.name.as_str()).text() == specifier);
    let mut exported = record
        .indirect_export_entries
        .iter()
        .chain(&record.star_export_entries)
        .filter(|entry| {
            entry
                .module_request
                .as_ref()
                .is_some_and(|request| ait_core::redact::redact(request.name.as_str()).text() == specifier)
        });
    imported.any(|entry| match &entry.import_name {
        ImportImportName::Name(name) => names.contains(name.name.as_str()),
        ImportImportName::Default(_) => names.contains("default"),
        ImportImportName::NamespaceObject | ImportImportName::Source(_) => true,
    }) || exported.any(|entry| match &entry.import_name {
        ExportImportName::Name(name) => names.contains(name.name.as_str()),
        _ => true,
    })
}

/// An import that may bind the target reaches it only where the file names the target, or
/// forwards what it imported: a namespace that the file neither reads by name nor exports
/// carries no direct use. A file that cannot be parsed stays open.
fn may_reach(file: &WorkspacePath, text: &str, specifier: &str, names: &BTreeSet<String>) -> bool {
    if spelling::may_spell(
        Path::new(file.as_str()),
        text,
        names.iter().map(String::as_str),
    ) {
        return true;
    }
    let allocator = Allocator::default();
    let Some(parsed) = module(&allocator, text, source_type(file)).filter(|parsed| parsed.clean) else {
        return true;
    };
    let record = &parsed.record;
    let bound: HashSet<&str> = record
        .import_entries
        .iter()
        .filter(|entry| ait_core::redact::redact(entry.module_request.name.as_str()).text() == specifier)
        .map(|entry| entry.local_name.name.as_str())
        .collect();
    // CommonJS forwards a module when an exports assignment holds a require.
    let forwards_required = text
        .lines()
        .any(|line| line.contains("exports") && line.contains("require("));
    let re_exported = record
        .star_export_entries
        .iter()
        .chain(&record.indirect_export_entries)
        .filter_map(|entry| entry.module_request.as_ref())
        .any(|request| ait_core::redact::redact(request.name.as_str()).text() == specifier);
    let mut computed = ComputedModuleRead::default();
    computed.visit_program(&parsed.program);
    forwards_required
        || re_exported
        || computed.found
        || record.local_export_entries.iter().any(|export| {
            export
                .local_name
                .name()
                .is_some_and(|name| bound.contains(name.as_str()))
        })
}

/// Whether a module object from `import()` or `require()` is read with a computed key, directly
/// or through the binding that holds it: that key can name the target without spelling it.
#[derive(Default)]
struct ComputedModuleRead {
    modules: HashSet<String>,
    found: bool,
}

fn loads_module(expression: &Expression<'_>) -> bool {
    match expression.get_inner_expression() {
        Expression::AwaitExpression(value) => loads_module(&value.argument),
        Expression::ImportExpression(_) => true,
        Expression::CallExpression(call) => call.callee.is_specific_id("require"),
        _ => false,
    }
}

impl<'a> Visit<'a> for ComputedModuleRead {
    fn visit_variable_declarator(&mut self, binding: &VariableDeclarator<'a>) {
        if let (BindingPattern::BindingIdentifier(name), Some(init)) = (&binding.id, &binding.init)
            && loads_module(init)
        {
            self.modules.insert(name.name.to_string());
        }
        walk::walk_variable_declarator(self, binding);
    }

    fn enter_node(&mut self, node: AstKind<'a>) {
        if let AstKind::ComputedMemberExpression(member) = node {
            let object = member.object.get_inner_expression();
            self.found |= loads_module(object)
                || matches!(object, Expression::Identifier(name) if self.modules.contains(name.name.as_str()));
        }
    }
}

/// Only a closed destructuring or immediate static member selection bounds
/// the exports read from a dynamic import. A namespace that escapes stays open.
struct Projection<'a> {
    names: &'a BTreeSet<String>,
    selected: HashSet<u32>,
    opaque: bool,
}

impl Projection<'_> {
    fn select(&mut self, expression: &Expression<'_>) {
        if let Expression::AwaitExpression(value) = expression.get_inner_expression()
            && let Expression::ImportExpression(import) = value.argument.get_inner_expression()
        {
            self.selected.insert(import.span.start);
        }
    }

    fn unrelated(&self, pattern: &BindingPattern<'_>) -> bool {
        let BindingPattern::ObjectPattern(object) = pattern else {
            return false;
        };
        object.rest.is_none() && object.properties.iter().all(|property| {
            matches!(&property.key, PropertyKey::StaticIdentifier(key) if !property.key.is_computed() && !self.names.contains(key.name.as_str()))
        })
    }
}

impl<'a> Visit<'a> for Projection<'_> {
    fn visit_variable_declarator(&mut self, binding: &VariableDeclarator<'a>) {
        if let Some(init) = &binding.init
            && self.unrelated(&binding.id)
        {
            self.select(init);
        }
        walk::walk_variable_declarator(self, binding);
    }

    fn visit_static_member_expression(&mut self, member: &StaticMemberExpression<'a>) {
        if !self.names.contains(member.property.name.as_str()) {
            self.select(&member.object);
        }
        walk::walk_static_member_expression(self, member);
    }

    fn enter_node(&mut self, node: AstKind<'a>) {
        match node {
            AstKind::ImportExpression(import) => self.opaque |= !self.selected.contains(&import.span.start),
            AstKind::CallExpression(call) => self.opaque |= call.callee.is_specific_id("require"),
            AstKind::TSImportEqualsDeclaration(_) | AstKind::TSImportType(_) => self.opaque = true,
            _ => {}
        }
    }
}
