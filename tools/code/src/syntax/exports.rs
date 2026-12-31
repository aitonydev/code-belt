//! The names that a TypeScript or JavaScript file offers under the name it uses itself.

use std::collections::HashSet;

use code_contract::WorkspacePath;
use oxc::allocator::Allocator;
use oxc::ast::ast::{
    AssignmentExpression, AssignmentTarget, ExportSpecifier, Expression, MemberExpression, ObjectExpression, ObjectPropertyKind,
};
use oxc::ast_visit::{Visit, walk};
use oxc::semantic::{IsGlobalReference, Scoping, SemanticBuilder};
use oxc::span::{GetSpan, Span};

use super::{Parser, byte, source_type};

/// Where `export { name }`, `export { name } from "…"` and the `{ name }` that a file assigns to
/// `module.exports` or `exports` spell each name. Empty when the file does not parse.
pub(crate) fn exports_under_own_name(text: &str, file: &WorkspacePath) -> HashSet<usize> {
    let allocator = Allocator::default();
    let parsed = Parser::new(&allocator, text, source_type(file)).parse();
    let mut found = Exports::default();
    found.visit_program(&parsed.program);
    found.names
}

#[derive(Default)]
struct Exports {
    names: HashSet<usize>,
}

impl<'a> Visit<'a> for Exports {
    fn visit_export_specifier(&mut self, specifier: &ExportSpecifier<'a>) {
        let (local, exported) = (specifier.local.span(), specifier.exported.span());
        if local == exported {
            self.names.insert(byte(local.start));
        }
    }

    fn visit_assignment_expression(&mut self, assign: &AssignmentExpression<'a>) {
        let properties = exported_object(assign)
            .into_iter()
            .flat_map(|object| &object.properties);
        self.names
            .extend(properties.filter_map(|property| match property {
                ObjectPropertyKind::ObjectProperty(property) if property.shorthand => Some(byte(property.key.span().start)),
                _ => None,
            }));
        walk::walk_assignment_expression(self, assign);
    }
}

/// The object of `module.exports = {…}` or `exports = {…}`.
pub(super) fn exported_object<'s, 'a>(assign: &'s AssignmentExpression<'a>) -> Option<&'s ObjectExpression<'a>> {
    let exports = match &assign.left {
        AssignmentTarget::AssignmentTargetIdentifier(name) => name.name == "exports",
        AssignmentTarget::StaticMemberExpression(member) => {
            member.property.name == "exports" && member.object.is_specific_id("module")
        }
        _ => false,
    };
    match assign.right.get_inner_expression() {
        Expression::ObjectExpression(object) if exports => Some(object),
        _ => None,
    }
}

/// Public declaration positions and unresolved writes. A `CommonJS` property can
/// have several candidates, of which only one survives a particular execution.
#[derive(Default)]
pub(crate) struct ExportSites {
    pub(crate) declarations: Vec<(usize, usize)>,
    pub(crate) uncertain: Vec<(usize, usize)>,
}

pub(crate) fn export_sites(text: &str, file: &WorkspacePath) -> Option<ExportSites> {
    let allocator = Allocator::default();
    let parsed = Parser::new(&allocator, text, source_type(file)).parse();
    if !parsed.diagnostics.is_empty() {
        return None;
    }
    let program = allocator.alloc(parsed.program);
    let outline = super::outline::from_program(text, program, false);
    let mut sites = ExportSites::default();
    sites.declarations.extend(
        outline
            .items
            .into_iter()
            .filter(|item| item.exported)
            .map(|item| (item.start, item.end)),
    );
    if text.contains("exports") || text.contains(r"\u") || text.contains(r"\x") {
        let built = SemanticBuilder::new_compiler().build(program);
        if !built.diagnostics.is_empty() {
            return None;
        }
        let mut reader = Assignments { scope: built.semantic.scoping(), sites: &mut sites };
        reader.visit_program(program);
    }
    sites.declarations.sort_unstable();
    Some(sites)
}

struct Assignments<'s> {
    scope: &'s Scoping,
    sites: &'s mut ExportSites,
}

impl Assignments<'_> {
    fn global(&self, expr: &Expression<'_>, name: &str) -> bool {
        expr.get_inner_expression()
            .get_identifier_reference()
            .is_some_and(|id| id.name.as_str() == name && id.is_global_reference(self.scope))
    }

    fn module_exports(&self, member: &MemberExpression<'_>) -> bool {
        self.global(member.object(), "module")
            && member
                .static_property_name()
                .is_some_and(|key| key.as_str() == Some("exports"))
    }

    fn exports(&self, expr: &Expression<'_>) -> bool {
        self.global(expr, "exports")
            || expr
                .get_inner_expression()
                .as_member_expression()
                .is_some_and(|member| self.module_exports(member))
    }

    fn replacement(&mut self, value: &Expression<'_>) {
        let Expression::ObjectExpression(object) = value.get_inner_expression() else {
            self.unknown(value.span());
            return;
        };
        for entry in &object.properties {
            match entry {
                ObjectPropertyKind::ObjectProperty(property) if property.key.static_name().is_some() => {
                    self.sites.declarations.push(bytes(property.key.span()));
                }
                _ => self.unknown(entry.span()),
            }
        }
    }

    fn unknown(&mut self, span: Span) {
        self.sites.uncertain.push(bytes(span));
    }

    fn assignment(&mut self, assign: &AssignmentExpression<'_>) {
        let Some(member) = assign.left.as_member_expression() else {
            return;
        };
        if self.exports(member.object()) {
            match member.static_property_info() {
                Some((key, _)) => self.sites.declarations.push(bytes(key)),
                None => self.unknown(member.span()),
            }
        } else if self.module_exports(member) {
            self.replacement(&assign.right);
        }
    }
}

fn bytes(span: Span) -> (usize, usize) {
    (byte(span.start), byte(span.end))
}

impl<'a> Visit<'a> for Assignments<'_> {
    fn visit_assignment_expression(&mut self, assign: &AssignmentExpression<'a>) {
        self.assignment(assign);
        walk::walk_assignment_expression(self, assign);
    }
}
