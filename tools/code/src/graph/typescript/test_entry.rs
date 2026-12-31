//! Test-runner calls bind execution roots independently of test-like filenames.

use std::collections::HashSet;

use oxc::ast::ast::{CallExpression, Expression, ImportDeclarationSpecifier, Program, Statement};
use oxc::ast_visit::{Visit, walk};
use oxc::semantic::{Scoping, SemanticBuilder, SymbolId};

pub(super) fn registered<'a>(program: &'a Program<'a>) -> Option<bool> {
    let imports: Vec<_> = program
        .body
        .iter()
        .filter_map(|statement| {
            let Statement::ImportDeclaration(import) = statement else {
                return None;
            };
            (import.import_kind.is_value() && matches!(import.source.value.as_str(), Some("bun:test" | "node:test")))
                .then_some(import)
        })
        .collect();
    if imports.is_empty() {
        return Some(false);
    }
    let built = SemanticBuilder::new_compiler().build(program);
    if !built.diagnostics.is_empty() {
        return None;
    }
    let bindings = imports
        .into_iter()
        .flat_map(|import| {
            import
                .specifiers
                .iter()
                .flatten()
                .filter_map(move |specifier| match specifier {
                    ImportDeclarationSpecifier::ImportSpecifier(named)
                        if named.import_kind.is_value()
                            && ["test", "it", "describe"].contains(&named.imported.name().as_str()) =>
                    {
                        Some(named.local.symbol_id())
                    }
                    ImportDeclarationSpecifier::ImportDefaultSpecifier(default)
                        if import.source.value.as_str() == Some("node:test") =>
                    {
                        Some(default.local.symbol_id())
                    }
                    _ => None,
                })
        })
        .collect();
    let mut registration = Registration { bindings, scoping: built.semantic.scoping(), found: false };
    registration.visit_program(program);
    Some(registration.found)
}

struct Registration<'s> {
    bindings: HashSet<SymbolId>,
    scoping: &'s Scoping,
    found: bool,
}

impl<'a> Visit<'a> for Registration<'_> {
    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        self.found |= root(&call.callee).is_some_and(|identifier| {
            identifier
                .reference_id
                .get()
                .and_then(|reference| self.scoping.get_reference(reference).symbol_id())
                .is_some_and(|symbol| self.bindings.contains(&symbol))
        });
        walk::walk_call_expression(self, call);
    }
}

fn root<'e, 'a>(expression: &'e Expression<'a>) -> Option<&'e oxc::ast::ast::IdentifierReference<'a>> {
    match expression {
        Expression::Identifier(identifier) => Some(identifier),
        Expression::StaticMemberExpression(member) => root(&member.object),
        Expression::CallExpression(call) => root(&call.callee),
        Expression::ParenthesizedExpression(parenthesized) => root(&parenthesized.expression),
        _ => None,
    }
}
