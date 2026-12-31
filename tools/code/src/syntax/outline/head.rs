use oxc::ast::ast::{BindingIdentifier, Expression, PropertyKey};
use oxc::ast_visit::Visit;
use oxc::span::Span;

use crate::syntax::byte;

/// The name of a key that is an identifier. A computed key and a text key name no identifier.
pub(super) fn static_key<'k>(key: &'k PropertyKey<'_>, computed: bool) -> Option<(&'k str, Span)> {
    match key {
        PropertyKey::StaticIdentifier(name) if !computed => Some((name.name.as_str(), name.span)),
        PropertyKey::PrivateIdentifier(name) => Some((name.name.as_str(), name.span)),
        _ => None,
    }
}

/// The head of a declaration: its text up to its body, or its first line when it has no body,
/// with each run of white space made one space.
pub(super) fn head(text: &str, node: Span, body: Option<u32>) -> String {
    let start = byte(node.start);
    let end = body.map_or_else(
        || {
            let whole = text.get(start..byte(node.end)).unwrap_or_default();
            start + whole.find('\n').unwrap_or(whole.len())
        },
        byte,
    );
    let words: Vec<&str> = text
        .get(start..end)
        .unwrap_or_default()
        .split_whitespace()
        .collect();
    words.join(" ").trim_end_matches(['{', ' ', ';']).to_owned()
}

/// Every name that a pattern binds, in the order of position.
#[derive(Default)]
pub(super) struct Bindings {
    pub(super) found: Vec<(String, Span)>,
}

impl<'a> Visit<'a> for Bindings {
    fn visit_binding_identifier(&mut self, id: &BindingIdentifier<'a>) {
        self.found.push((id.name.as_str().to_owned(), id.span));
    }
    // A default value is an expression: a function in it binds names of its own.
    fn visit_expression(&mut self, _expression: &Expression<'a>) {}
}
