//! TypeScript can collapse structurally identical namespace alternatives to
//! a single type. Follow the selected property through each imported variable
//! before asking the server for the source of that module and its local uses.

use std::collections::{BTreeMap, HashMap, HashSet};

use code_contract::WorkspacePath;
use oxc::allocator::Allocator;
use oxc::ast::{
    AstKind,
    ast::{BindingPattern, Expression},
};
use oxc::semantic::{Scoping, SemanticBuilder, SymbolId};
use oxc::syntax::module_record::{ExportExportName, ImportImportName};

use super::{Examined, Failure, Listed, Provider, Question, Said, SourceDefinition, failed, source_type};
use crate::syntax::module;
use crate::workspace::{Candidate, occurrence_at};

impl Provider {
    pub(super) fn namespace_sources(
        &mut self,
        question: &Question<'_>,
        examined: &mut BTreeMap<WorkspacePath, Vec<Examined>>,
        uses: &mut Listed,
    ) -> Result<(), Failure> {
        let mut consumers = examined
            .iter_mut()
            .filter_map(|(file, sites)| {
                let source = question.candidates.get(file)?;
                (!source.bindings.is_empty()).then_some((file, source, sites))
            })
            .peekable();
        if consumers.peek().is_none() || !direct_export(question) {
            return Ok(());
        }
        for (file, source, sites) in consumers {
            for (key, offset) in selections(file, source) {
                self.namespace_member(question, file, source, sites, (key, offset), uses)?;
            }
        }
        Ok(())
    }

    fn namespace_member(
        &mut self,
        question: &Question<'_>,
        file: &WorkspacePath,
        source: &Candidate,
        sites: &mut [Examined],
        (key, offset): (usize, usize),
        uses: &mut Listed,
    ) -> Result<(), Failure> {
        let Some(site) = sites
            .iter_mut()
            .find(|s| s.occurrence.start_byte == key && matches!(s.said, Said::Defined(_)))
        else {
            return Ok(());
        };
        let at = occurrence_at(&source.text, offset, offset).map_err(failed)?;
        let files = self.navigate::<SourceDefinition>(file, &at, question.stop)?;
        if files
            .iter()
            .any(|(path, _)| path.as_ref() == Some(question.target_file))
        {
            site.said = self.confirm_use(question, file, &site.occurrence, uses)?;
        }
        Ok(())
    }
}

fn direct_export(question: &Question<'_>) -> bool {
    let Some(target) = question.candidates.get(question.target_file) else {
        return false;
    };
    let arena = Allocator::default();
    let Some(script) = module(&arena, &target.text, source_type(question.target_file)).filter(|script| script.clean) else {
        return false;
    };
    script.record.local_export_entries.iter().any(|entry| {
        let ExportExportName::Name(export) = &entry.export_name else {
            return false;
        };
        export.name == question.name
            && question
                .declarations
                .iter()
                .any(|d| usize::try_from(export.span.start) == Ok(d.start_byte))
    })
}

fn selections(file: &WorkspacePath, source: &Candidate) -> Vec<(usize, usize)> {
    let arena = Allocator::default();
    let Some(script) = module(&arena, &source.text, source_type(file)).filter(|script| script.clean) else {
        return Vec::new();
    };
    let namespaces = script
        .record
        .import_entries
        .iter()
        .filter(|entry| matches!(entry.import_name, ImportImportName::NamespaceObject) && !entry.is_type);
    let built = SemanticBuilder::new_compiler()
        .with_build_nodes(true)
        .build(&script.program);
    if !built.diagnostics.is_empty() {
        return Vec::new();
    }
    let scope = built.semantic.scoping();
    let modules: HashMap<_, _> = namespaces
        .filter_map(|entry| {
            let id = scope.get_root_binding(entry.local_name.name.into())?;
            Some((
                id,
                usize::try_from(entry.module_request.span.start).ok()? + 1,
            ))
        })
        .collect();
    let keys: HashSet<_> = source.bindings.iter().map(|b| b.key).collect();
    let bindings = built.semantic.nodes().iter().filter_map(|node| {
        let AstKind::VariableDeclarator(decl) = node.kind() else {
            return None;
        };
        let BindingPattern::ObjectPattern(pattern) = &decl.id else {
            return None;
        };
        Some((pattern, decl.init.as_ref()?))
    });
    let mut found = Vec::new();
    for (pattern, init) in bindings {
        let selected = pattern.properties.iter().filter_map(|property| {
            usize::try_from(property.span.start)
                .ok()
                .filter(|at| keys.contains(at))
        });
        let offsets = module_offsets(scope, &modules, init);
        for key in selected {
            found.extend(offsets.iter().map(|&offset| (key, offset)));
        }
    }
    found
}

fn module_offsets(scope: &Scoping, modules: &HashMap<SymbolId, usize>, init: &Expression<'_>) -> Vec<usize> {
    let mut pending = vec![init];
    let mut found = Vec::new();
    while let Some(value) = pending.pop() {
        match value.get_inner_expression() {
            Expression::ConditionalExpression(choice) => pending.extend([&choice.consequent, &choice.alternate]),
            Expression::Identifier(name) => {
                let id = name
                    .reference_id
                    .get()
                    .and_then(|id| scope.get_reference(id).symbol_id());
                found.extend(id.and_then(|id| modules.get(&id)).copied());
            }
            _ => {}
        }
    }
    found
}
