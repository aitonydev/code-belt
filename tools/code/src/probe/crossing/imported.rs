//! The imported calls and direct forwarding functions admitted by the type-safety probe.

use std::collections::{BTreeMap, HashSet};

use code_contract::{CrossingSource, WorkspacePath};
use oxc::ast::ast::{
    Declaration, Expression, IdentifierReference, ImportDeclaration, ImportDeclarationSpecifier, Program, Statement,
    TSAsExpression,
};
use oxc::semantic::{Scoping, SymbolId};
use oxc::span::{GetSpan, Span};

use super::{call_source, parse, unwrapped};

#[derive(Clone, Copy)]
pub(crate) struct ImportedCall {
    pub(crate) call: Span,
    pub(crate) import: Span,
}

#[derive(Default)]
pub(super) struct Imported {
    imports: BTreeMap<String, Span>,
    casts: Vec<(String, Span)>,
    node_process: HashSet<SymbolId>,
}

impl Imported {
    pub(super) fn from_program(program: &Program<'_>) -> Self {
        let mut imported = Self::default();
        for statement in &program.body {
            if let Statement::ImportDeclaration(declaration) = statement {
                imported.import(declaration);
            }
        }
        imported
    }

    pub(super) fn calls(self) -> Vec<ImportedCall> {
        self.casts
            .into_iter()
            .filter_map(|(name, call)| {
                self.imports
                    .get(&name)
                    .map(|&import| ImportedCall { call, import })
            })
            .collect()
    }

    pub(super) fn import(&mut self, declaration: &ImportDeclaration<'_>) {
        if !declaration.import_kind.is_value() {
            return;
        }
        if declaration.source.value.as_str() == Some("node:process") {
            self.node_process.extend(
                declaration
                    .specifiers
                    .iter()
                    .flatten()
                    .filter_map(node_process_import),
            );
        }
        let relative = declaration
            .source
            .value
            .as_str()
            .is_some_and(|path| path.starts_with("./") || path.starts_with("../"));
        if relative {
            self.imports.extend(
                declaration
                    .specifiers
                    .iter()
                    .flatten()
                    .filter_map(|specifier| named_import(specifier, declaration.source.span)),
            );
        }
    }

    pub(super) fn is_node_process_reference(&self, identifier: &IdentifierReference<'_>, scoping: &Scoping) -> bool {
        identifier.reference_id.get().is_some_and(|reference| {
            scoping
                .get_reference(reference)
                .symbol_id()
                .is_some_and(|symbol| self.node_process.contains(&symbol))
        })
    }

    pub(super) fn cast(&mut self, cast: &TSAsExpression<'_>) {
        if let Expression::CallExpression(call) = unwrapped(&cast.expression)
            && let Expression::Identifier(name) = &call.callee
            && !call.optional
        {
            self.casts
                .push((name.name.as_str().to_owned(), call.span()));
        }
    }
}

fn node_process_import(specifier: &ImportDeclarationSpecifier<'_>) -> Option<SymbolId> {
    let ImportDeclarationSpecifier::ImportDefaultSpecifier(default) = specifier else {
        return None;
    };
    (default.local.name == "process").then(|| default.local.symbol_id())
}

fn named_import(specifier: &ImportDeclarationSpecifier<'_>, span: Span) -> Option<(String, Span)> {
    let ImportDeclarationSpecifier::ImportSpecifier(named) = specifier else {
        return None;
    };
    named
        .import_kind
        .is_value()
        .then(|| (named.local.name.as_str().to_owned(), span))
}

/// The declaration name spans of direct exported JSON readers. A body with more than a single
/// return can validate its input or change the value, so it is outside this population.
pub(crate) fn json_readers(file: &WorkspacePath, text: &str) -> Option<Vec<Span>> {
    let allocator = oxc::allocator::Allocator::default();
    let (program, scoping) = parse(&allocator, file, text)?;
    Some(
        program
            .body
            .iter()
            .filter_map(|statement| exported_reader(statement, &scoping))
            .collect(),
    )
}

fn exported_reader(statement: &Statement<'_>, scoping: &Scoping) -> Option<Span> {
    let Statement::ExportDeclaration(export) = statement else {
        return None;
    };
    let Declaration::FunctionDeclaration(function) = &export.declaration else {
        return None;
    };
    let [Statement::ReturnStatement(ret)] = function.body.as_ref()?.statements.as_slice() else {
        return None;
    };
    let Expression::CallExpression(call) = unwrapped(ret.argument.as_ref()?) else {
        return None;
    };
    let name = function.id.as_ref()?.span;
    ((
        call_source(call, scoping),
        call.optional,
        function.generator,
        call.arguments.len(),
    ) == (Some(CrossingSource::JsonParse), false, false, 1)
        && call.arguments.first()?.as_expression().is_some())
    .then_some(name)
}
