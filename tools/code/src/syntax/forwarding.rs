//! Syntactic ways a callable value can acquire another spelling. These
//! positions only select questions for the compiler. No text match is a call.

use std::collections::{HashMap, HashSet};
use std::ops::Range;

use oxc::ast::{
    AstKind,
    ast::{AssignmentExpression, Expression, MemberExpression, ObjectExpression, ObjectPropertyKind, VariableDeclarator},
};
use oxc::span::{GetSpan, Span};

use super::byte;

#[derive(Default)]
pub(super) struct Index {
    names: HashMap<String, Sites>,
    owners: HashMap<u32, Span>,
    /// The objects that a file assigns to `module.exports` or `exports`.
    exported: HashSet<u32>,
}

#[derive(Default, Clone)]
pub(crate) struct Sites {
    pub renames: Vec<String>,
    pub forwards: Vec<Forward>,
    pub calls: Vec<Call>,
    pub writes: Vec<Call>,
}

#[derive(Clone)]
pub(crate) struct Forward {
    pub value: Range<usize>,
    pub key: Range<usize>,
    pub name: String,
    pub destination: Destination,
}

#[derive(Clone)]
pub(crate) enum Destination {
    Constant,
    Member {
        owner: Option<Range<usize>>,
        obscured: bool,
        /// Whether the object is what the module exports.
        exported: bool,
    },
}

#[derive(Clone)]
pub(crate) struct Call {
    pub token: Range<usize>,
    pub receiver: Option<Range<usize>>,
}

fn range(span: Span) -> Range<usize> {
    byte(span.start)..byte(span.end)
}

impl Index {
    pub(super) fn sites(&self, name: &str) -> Option<&Sites> {
        self.names.get(name)
    }

    pub(super) fn observe(&mut self, kind: AstKind<'_>) {
        match kind {
            AstKind::ObjectExpression(object) => self.object(object),
            AstKind::CallExpression(call) => self.call(&call.callee),
            AstKind::ExportSpecifier(export) => self.rename(
                export.local.name().as_str(),
                export.exported.name().as_str(),
            ),
            AstKind::ImportSpecifier(import) => self.rename(import.imported.name().as_str(), import.local.name.as_str()),
            _ => self.write(kind),
        }
    }

    fn rename(&mut self, from: &str, to: &str) {
        // The import itself makes this file part of the provider's project,
        // even if the consumer only passes the binding to another function.
        let sites = self.names.entry(from.to_owned()).or_default();
        if from != to {
            sites.renames.push(to.to_owned());
        }
    }

    pub(super) fn constant(&mut self, item: &VariableDeclarator<'_>) {
        let Some(binding) = item.id.get_binding_identifier() else {
            return;
        };
        let Some(value) = item.init.as_ref().map(Expression::get_inner_expression) else {
            return;
        };
        if let Expression::ObjectExpression(object) = value {
            self.owners.insert(object.span.start, binding.span);
        }
        self.forward(
            value,
            binding.name.as_str(),
            binding.span,
            Destination::Constant,
        );
    }

    // Last write wins. A spread or an unknown key can replace any earlier
    // property, but cannot replace a later explicit one.
    fn object(&mut self, object: &ObjectExpression<'_>) {
        let owner = self.owners.remove(&object.span.start);
        let exported = self.exported.remove(&object.span.start);
        let mut seen = HashSet::new();
        let mut obscured = false;
        for entry in object.properties.iter().rev() {
            let Some((name, property)) = named_property(entry) else {
                obscured = true;
                continue;
            };
            if seen.insert(name.clone()) {
                self.forward(
                    property.value.get_inner_expression(),
                    &name,
                    property.key.span(),
                    Destination::Member { owner: owner.map(range), obscured, exported },
                );
            }
        }
    }

    fn write(&mut self, kind: AstKind<'_>) {
        let member = match kind {
            AstKind::AssignmentExpression(assign) => {
                self.export(assign);
                assign.left.as_member_expression()
            }
            AstKind::UpdateExpression(update) => update.argument.as_member_expression(),
            AstKind::UnaryExpression(unary) if unary.operator.is_delete() => unary.argument.as_member_expression(),
            _ => None,
        };
        if let Some(member) = member {
            self.property_write(member);
        }
    }

    /// Notes the object of `module.exports = {…}` or `exports = {…}`.
    fn export(&mut self, assign: &AssignmentExpression<'_>) {
        self.exported
            .extend(super::exports::exported_object(assign).map(|object| object.span.start));
    }

    fn property_write(&mut self, member: &MemberExpression<'_>) {
        let Some((span, key)) = member.static_property_info() else {
            return;
        };
        let Some(name) = key.as_str() else { return };
        let receiver = member
            .object()
            .get_identifier_reference()
            .map(|id| range(id.span));
        self.names
            .entry(name.to_owned())
            .or_default()
            .writes
            .push(Call { token: range(span), receiver });
    }

    fn forward(&mut self, value: &Expression<'_>, name: &str, key: Span, destination: Destination) {
        let Expression::Identifier(identifier) = value else {
            return;
        };
        self.names
            .entry(identifier.name.to_string())
            .or_default()
            .forwards
            .push(Forward { value: range(identifier.span), key: range(key), name: name.to_owned(), destination });
    }

    fn call(&mut self, expression: &Expression<'_>) {
        let Some((name, span)) = super::usage::callee(expression) else {
            return;
        };
        let receiver = expression
            .get_inner_expression()
            .as_member_expression()
            .and_then(|member| member.object().get_identifier_reference())
            .map(|identifier| range(identifier.span));
        self.names
            .entry(name.to_owned())
            .or_default()
            .calls
            .push(Call { token: range(span), receiver });
    }
}

fn named_property<'s, 'a>(entry: &'s ObjectPropertyKind<'a>) -> Option<(String, &'s oxc::ast::ast::ObjectProperty<'a>)> {
    let ObjectPropertyKind::ObjectProperty(property) = entry else {
        return None;
    };
    let name = property.key.static_name()?.as_str()?.to_owned();
    Some((name, property))
}
