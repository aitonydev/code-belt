//! The usage that each node of the syntax tree names for the identifiers that it contains.

use code_contract::Usage;
use oxc::ast::AstKind;
use oxc::ast::ast::{
    BindingPattern, BindingProperty, CallExpression, ExportFromDeclaration, ExportNamedDeclaration, ExportSpecifier,
    Expression, ImportDeclarationSpecifier, NewExpression, PropertyKey, TSImportEqualsDeclaration, TSTypeName, TSTypeReference,
};
use oxc::ast_visit::{Visit, walk};
use oxc::span::GetSpan;

use super::{Identifier, Usages};
use crate::syntax::byte;

impl Usages {
    fn mark(&mut self, start: u32, usage: Usage) {
        self.found.entry(byte(start)).or_insert(usage);
    }

    /// The callee of a call or of `new`: a name, or the member of an object.
    fn callee(&mut self, callee: &Expression<'_>, usage: Usage) {
        if let Some((_, span)) = super::callee(callee) {
            self.mark(span.start, usage);
        }
    }
}

impl<'a> Visit<'a> for Usages {
    fn enter_node(&mut self, kind: AstKind<'a>) {
        if matches!(
            kind,
            AstKind::IdentifierName(_)
                | AstKind::IdentifierReference(_)
                | AstKind::BindingIdentifier(_)
                | AstKind::JSXIdentifier(_)
                | AstKind::PrivateIdentifier(_)
                | AstKind::LabelIdentifier(_)
        ) {
            let span = kind.span();
            self.identifiers.push(Identifier {
                start: byte(span.start),
                end: byte(span.end),
                declares: matches!(kind, AstKind::BindingIdentifier(_)),
            });
        }
    }

    fn visit_call_expression(&mut self, it: &CallExpression<'a>) {
        self.callee(&it.callee, Usage::Call);
        walk::walk_call_expression(self, it);
    }

    fn visit_new_expression(&mut self, it: &NewExpression<'a>) {
        self.callee(&it.callee, Usage::Construct);
        walk::walk_new_expression(self, it);
    }

    fn visit_ts_type_reference(&mut self, it: &TSTypeReference<'a>) {
        match &it.type_name {
            TSTypeName::IdentifierReference(name) => self.mark(name.span.start, Usage::Type),
            TSTypeName::QualifiedName(name) => self.mark(name.right.span.start, Usage::Type),
            TSTypeName::ThisExpression(_) => {}
        }
        walk::walk_ts_type_reference(self, it);
    }

    fn visit_import_declaration_specifier(&mut self, it: &ImportDeclarationSpecifier<'a>) {
        match it {
            ImportDeclarationSpecifier::ImportSpecifier(it) => {
                let renamed = it.imported.span() != it.local.span;
                let usage = if renamed {
                    self.mark(it.local.span.start, Usage::AliasBinding);
                    Usage::ImportUnderAnotherName
                } else {
                    Usage::Import
                };
                self.mark(it.imported.span().start, usage);
            }
            ImportDeclarationSpecifier::ImportDefaultSpecifier(it) => {
                self.mark(it.local.span.start, Usage::AliasBinding);
            }
            ImportDeclarationSpecifier::ImportNamespaceSpecifier(_) => {}
        }
        walk::walk_import_declaration_specifier(self, it);
    }

    fn visit_ts_import_equals_declaration(&mut self, it: &TSImportEqualsDeclaration<'a>) {
        self.mark(it.id.span.start, Usage::Import);
        walk::walk_ts_import_equals_declaration(self, it);
    }

    fn visit_export_from_declaration(&mut self, it: &ExportFromDeclaration<'a>) {
        self.from_another_module = true;
        walk::walk_export_from_declaration(self, it);
    }

    fn visit_export_named_declaration(&mut self, it: &ExportNamedDeclaration<'a>) {
        self.from_another_module = false;
        walk::walk_export_named_declaration(self, it);
    }

    fn visit_export_specifier(&mut self, it: &ExportSpecifier<'a>) {
        let usage = if self.from_another_module {
            Usage::ReExport
        } else {
            Usage::Export
        };
        self.mark(it.local.span().start, usage);
        self.mark(it.exported.span().start, usage);
        walk::walk_export_specifier(self, it);
    }

    fn visit_binding_property(&mut self, it: &BindingProperty<'a>) {
        if !it.key.is_computed()
            && !it.shorthand
            && let PropertyKey::StaticIdentifier(_) = &it.key
            && let BindingPattern::BindingIdentifier(local) = &it.value
        {
            self.mark(local.span.start, Usage::AliasBinding);
        }
        walk::walk_binding_property(self, it);
    }
}
