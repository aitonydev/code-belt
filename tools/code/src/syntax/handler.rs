//! A handler named by a tag: an object key or a string argument that spells a name, beside the
//! function that handles it, as Effect's `catchTags({ NotFound: (error) => … })`,
//! `catchTag("NotFound", (error) => …)` and `Match.tag("NotFound", …)` write it. The compiler
//! does not link the key or the string to the tagged class; the type of the handler's first
//! parameter does.

use std::collections::BTreeMap;
use std::ops::Range;

use code_contract::WorkspacePath;
use oxc::allocator::Allocator;
use oxc::ast::AstKind;
use oxc::ast::ast::{Argument, BindingPattern, Expression, FormalParameters, ObjectPropertyKind, PropertyKey};
use oxc::ast_visit::Visit;
use oxc::parser::Parser;
use oxc::span::Span;

use super::{byte, source_type};

/// The handler that a tag names.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Handler {
    /// Its first parameter is one name, at these bytes, whose type the compiler can give.
    Parameter(Range<usize>),
    /// A key's handler takes no parameter, or destructures it, so no name carries the handled
    /// type. A string tag beside such a function, as a test title is, names nothing.
    Unnamed,
}

/// The handlers of one file, by the bytes of the tag that names each: an object key, or a string
/// argument followed by a function argument.
#[derive(Default)]
pub(crate) struct Handlers(BTreeMap<usize, (usize, Handler)>);

impl Handlers {
    pub(crate) fn of(text: &str, file: &WorkspacePath) -> Self {
        let allocator = Allocator::default();
        let parsed = Parser::new(&allocator, text, source_type(file)).parse();
        let mut found = Self::default();
        found.visit_program(&parsed.program);
        found
    }

    /// The handler that the tag at a byte names.
    pub(crate) fn at(&self, byte: usize) -> Option<&Handler> {
        let (_, (end, handler)) = self.0.range(..=byte).next_back()?;
        (byte < *end).then_some(handler)
    }

    fn add(&mut self, tag: Span, handler: Option<Handler>) {
        if let Some(handler) = handler {
            self.0
                .entry(byte(tag.start))
                .or_insert_with(|| (byte(tag.end), handler));
        }
    }

    fn add_map(&mut self, argument: &Argument<'_>) {
        let Argument::ObjectExpression(map) = argument else {
            return;
        };
        for property in &map.properties {
            if let ObjectPropertyKind::ObjectProperty(property) = property
                && let Some(key) = key_span(&property.key)
            {
                self.add(key, first_parameter(&property.value));
            }
        }
    }
}

impl<'a> Visit<'a> for Handlers {
    // Only a map or a tag passed to a call names a handler; an object that is merely assigned
    // is not handled by anyone the compiler can see.
    fn enter_node(&mut self, node: AstKind<'a>) {
        let AstKind::CallExpression(call) = node else {
            return;
        };
        for argument in &call.arguments {
            self.add_map(argument);
        }
        for (tag, handler) in call.arguments.iter().zip(call.arguments.iter().skip(1)) {
            if let Argument::StringLiteral(tag) = tag {
                let handler = handler.as_expression().and_then(first_parameter);
                self.add(
                    tag.span,
                    handler.filter(|handler| matches!(handler, Handler::Parameter(_))),
                );
            }
        }
    }
}

fn key_span(key: &PropertyKey<'_>) -> Option<Span> {
    match key {
        PropertyKey::StaticIdentifier(key) => Some(key.span),
        PropertyKey::StaticStringLiteral(key) => Some(key.span),
        _ => None,
    }
}

fn first_parameter(value: &Expression<'_>) -> Option<Handler> {
    let parameters: &FormalParameters<'_> = match value.get_inner_expression() {
        Expression::ArrowFunctionExpression(function) => &function.params,
        Expression::FunctionExpression(function) => &function.params,
        _ => return None,
    };
    Some(
        match parameters.items.first().map(|parameter| &parameter.pattern) {
            Some(BindingPattern::BindingIdentifier(name)) => Handler::Parameter(byte(name.span.start)..byte(name.span.end)),
            _ => Handler::Unnamed,
        },
    )
}

#[cfg(test)]
mod tests;
