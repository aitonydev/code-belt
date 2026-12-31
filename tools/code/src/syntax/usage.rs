//! What each identifier of a file does, as its syntax tree says it: the usage of a reference.
//!
//! The answer is a map from the byte where an identifier starts to its usage. An identifier
//! that is in no node named here is used in another way, which the contract calls `other`.

mod visit;

use std::collections::HashMap;

use code_contract::{Usage, WorkspacePath};
use oxc::allocator::Allocator;
use oxc::ast_visit::Visit;
use oxc::parser::Parser;

use super::source_type;

/// A call is located at the invoked name, including the property of a member call.
pub(super) fn callee<'a>(expression: &'a oxc::ast::ast::Expression<'_>) -> Option<(&'a str, oxc::span::Span)> {
    use oxc::ast::ast::Expression;
    match expression.get_inner_expression() {
        Expression::Identifier(name) => Some((name.name.as_str(), name.span)),
        Expression::StaticMemberExpression(member) => Some((member.property.name.as_str(), member.property.span)),
        Expression::PrivateFieldExpression(member) => Some((member.field.name.as_str(), member.field.span)),
        _ => None,
    }
}

/// The usage of each identifier that a node names, by the byte where it starts. `None`: the
/// file could not be parsed.
pub(crate) fn usages(text: &str, file: &WorkspacePath) -> Option<HashMap<usize, Usage>> {
    Some(read(text, file)?.found)
}

/// Every identifier of code in source order; declaration bindings are included so they can
/// receive the verdict "not a reference". Nested function bodies remain in the population.
pub(crate) fn identifiers(text: &str, file: &WorkspacePath) -> Option<Vec<Identifier>> {
    Some(read(text, file)?.identifiers)
}

pub(crate) struct Identifier {
    pub start: usize,
    pub end: usize,
    pub declares: bool,
}

fn read(text: &str, file: &WorkspacePath) -> Option<Usages> {
    let allocator = Allocator::default();
    let parsed = Parser::new(&allocator, text, source_type(file)).parse();
    if parsed.fatal_error {
        return None;
    }
    let mut reader = Usages::default();
    reader.visit_program(&parsed.program);
    reader
        .identifiers
        .sort_by_key(|identifier| identifier.start);
    reader
        .identifiers
        .dedup_by_key(|identifier| identifier.start);
    Some(reader)
}

#[derive(Default)]
struct Usages {
    identifiers: Vec<Identifier>,
    found: HashMap<usize, Usage>,
    /// Whether the export statement that the walk is inside names another module.
    from_another_module: bool,
}

#[cfg(test)]
#[path = "usage/usage_tests.rs"]
mod tests;
