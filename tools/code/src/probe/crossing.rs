//! The crossings of the type-safety probe: each place where a TypeScript file reads a value from
//! outside the program, and what the same expression does with it. A crossing is judged by its
//! context alone. A cast of it asserts it; a validator-shaped call needs semantic qualification;
//! any other use is unchecked. A value that flows through a variable is unchecked.

use std::collections::HashSet;

use code_contract::{CrossingSource, WorkspacePath};
use oxc::allocator::Allocator;
use oxc::ast::ast::{Argument, CallExpression, Expression, Program, StaticMemberExpression, TSAsExpression};
use oxc::ast_visit::{Visit, walk};
use oxc::parser::Parser;
use oxc::semantic::{IsGlobalReference, Scoping, SemanticBuilder};
use oxc::span::GetSpan;

mod imported;

pub(crate) use imported::{ImportedCall, json_readers};

/// Method names that suggest validation without proving its runtime behavior.
const VALIDATION_METHODS: [&str; 5] = [
    "parse",
    "safeParse",
    "parseAsync",
    "safeParseAsync",
    "assert",
];

/// What the expression of a crossing does with the value, by its context.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Guard {
    UnqualifiedValidation,
    Asserted,
    Unchecked,
}

/// One crossing: the bytes of the expression that reads the value, its source, and its guard.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Crossing {
    pub(crate) start: u32,
    pub(crate) end: u32,
    pub(crate) source: CrossingSource,
    pub(crate) guard: Guard,
}

/// The crossings and candidate imported calls of one TypeScript or JavaScript file.
pub(crate) fn find(text: &str, file: &WorkspacePath) -> Option<(Vec<Crossing>, Vec<ImportedCall>)> {
    let allocator = Allocator::default();
    let (program, scoping) = parse(&allocator, file, text)?;
    let imported = imported::Imported::from_program(program);
    let mut finder = Finder::new(imported, &scoping);
    finder.visit_program(program);
    let imported = std::mem::take(&mut finder.imported).calls();
    Some((finder.crossings(), imported))
}

fn parse<'a>(allocator: &'a Allocator, file: &WorkspacePath, text: &'a str) -> Option<(&'a Program<'a>, Scoping)> {
    let source_type = crate::syntax::source_type(file);
    let parsed = Parser::new(allocator, text, source_type).parse();
    if !parsed.diagnostics.is_empty() {
        return None;
    }
    let program = allocator.alloc(parsed.program);
    let built = SemanticBuilder::new_compiler().build(program);
    if !built.diagnostics.is_empty() {
        return None;
    }
    Some((program, built.semantic.into_scoping()))
}

struct Finder<'s> {
    imported: imported::Imported,
    scoping: &'s Scoping,
    /// Each crossing with its span and source, in the order of the text.
    found: Vec<(u32, u32, CrossingSource)>,
    /// The start of each expression passed to a call with a validation-shaped method name.
    validation_candidates: HashSet<u32>,
    /// The start of each expression that a cast takes as its operand.
    asserted: HashSet<u32>,
}

impl<'s> Finder<'s> {
    fn new(imported: imported::Imported, scoping: &'s Scoping) -> Self {
        Self { imported, scoping, found: Vec::new(), validation_candidates: HashSet::new(), asserted: HashSet::new() }
    }

    fn crossings(self) -> Vec<Crossing> {
        self.found
            .into_iter()
            .map(|(start, end, source)| {
                let guard = if self.validation_candidates.contains(&start) {
                    Guard::UnqualifiedValidation
                } else if self.asserted.contains(&start) {
                    Guard::Asserted
                } else {
                    Guard::Unchecked
                };
                Crossing { start, end, source, guard }
            })
            .collect()
    }
}

impl<'a> Visit<'a> for Finder<'_> {
    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        if let Some(source) = call_source(call, self.scoping) {
            let span = call.span();
            self.found.push((span.start, span.end, source));
        }
        if is_validation_candidate(call) {
            self.validation_candidates.extend(
                call.arguments
                    .iter()
                    .filter_map(argument_expression)
                    .map(read_start),
            );
        }
        walk::walk_call_expression(self, call);
    }

    fn visit_ts_as_expression(&mut self, cast: &TSAsExpression<'a>) {
        self.asserted.insert(read_start(&cast.expression));
        self.imported.cast(cast);
        walk::walk_ts_as_expression(self, cast);
    }

    fn visit_static_member_expression(&mut self, member: &StaticMemberExpression<'a>) {
        if is_process_env(&member.object, self.scoping, &self.imported) {
            let span = member.span();
            self.found
                .push((span.start, span.end, CrossingSource::EnvironmentVariable));
        }
        walk::walk_static_member_expression(self, member);
    }
}

/// The source of a call that reads a value from outside: `JSON.parse(...)`, or `x.json()`.
fn call_source(call: &CallExpression<'_>, scoping: &Scoping) -> Option<CrossingSource> {
    let Expression::StaticMemberExpression(member) = unwrapped(&call.callee) else {
        return None;
    };
    let name = member.property.name.as_str();
    if name == "parse" && is_global_identifier(&member.object, "JSON", scoping) {
        return Some(CrossingSource::JsonParse);
    }
    (name == "json" && call.arguments.is_empty()).then_some(CrossingSource::ResponseJson)
}

fn is_validation_candidate(call: &CallExpression<'_>) -> bool {
    matches!(
        unwrapped(&call.callee),
        Expression::StaticMemberExpression(member)
            if VALIDATION_METHODS.contains(&member.property.name.as_str())
    )
}

fn is_process_env(object: &Expression<'_>, scoping: &Scoping, imported: &imported::Imported) -> bool {
    matches!(
        unwrapped(object),
        Expression::StaticMemberExpression(member)
            if member.property.name.as_str() == "env"
                && is_process_identifier(&member.object, scoping, imported)
    )
}

fn is_process_identifier(expression: &Expression<'_>, scoping: &Scoping, imported: &imported::Imported) -> bool {
    let Expression::Identifier(identifier) = unwrapped(expression) else {
        return false;
    };
    identifier.name == "process"
        && (identifier.is_global_reference(scoping) || imported.is_node_process_reference(identifier, scoping))
}

fn is_global_identifier(expression: &Expression<'_>, name: &str, scoping: &Scoping) -> bool {
    matches!(
        unwrapped(expression),
        Expression::Identifier(identifier)
            if identifier.name.as_str() == name && identifier.is_global_reference(scoping)
    )
}

fn argument_expression<'a, 'b>(argument: &'b Argument<'a>) -> Option<&'b Expression<'a>> {
    argument.as_expression()
}

/// The start of the read that an expression stands for, after the `await` and parentheses that
/// wrap it: `(await res.json()) as T` reads at `res`.
fn read_start(expression: &Expression<'_>) -> u32 {
    unwrapped(expression).span().start
}

fn unwrapped<'e, 'a>(expression: &'e Expression<'a>) -> &'e Expression<'a> {
    match expression {
        Expression::AwaitExpression(wait) => unwrapped(&wait.argument),
        Expression::ParenthesizedExpression(parenthesized) => unwrapped(&parenthesized.expression),
        other => other,
    }
}

#[cfg(test)]
#[path = "crossing_tests.rs"]
mod tests;
