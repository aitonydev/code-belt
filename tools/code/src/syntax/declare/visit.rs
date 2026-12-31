use std::cell::Cell;

use oxc::ast::AstKind;
use oxc::ast::ast::{
    AccessorProperty, BindingIdentifier, BindingPattern, Class, ClassType, FormalParameter, Function, FunctionType,
    ImportDeclaration, MethodDefinition, PropertyDefinition, Statement, TSEnumDeclaration, TSEnumMember, TSEnumMemberName,
    TSImportEqualsDeclaration, TSInterfaceDeclaration, TSMethodSignature, TSNamespaceDeclaration, TSPropertySignature, TSType,
    TSTypeAliasDeclaration, TSTypeLiteral, TSTypeParameter,
};
use oxc::ast_visit::{Visit, walk};
use oxc::syntax::scope::{ScopeFlags, ScopeId};

use super::{Declarations, Frame, Scope};

impl<'a> Visit<'a> for Declarations<'_> {
    fn enter_scope(&mut self, _flags: ScopeFlags, _scope_id: &Cell<Option<ScopeId>>) {
        let body = self.namespace_body.take();
        let scope = match body.and_then(|at| Some((at, self.containers.get(at)?.key))) {
            Some((container, key)) => Scope { key, holder: Some(container) },
            None => Scope { key: self.fresh(), holder: None },
        };
        self.scopes.push(scope);
    }

    fn leave_scope(&mut self) {
        self.scopes.pop();
    }

    fn visit_statement(&mut self, statement: &Statement<'a>) {
        if self.scopes.len() == 1
            && let Some(assigned) = super::super::outline::assigned(statement)
        {
            self.assigned(&assigned);
        }
        walk::walk_statement(self, statement);
    }
    fn visit_binding_identifier(&mut self, id: &BindingIdentifier<'a>) {
        if self.imports == 0 && !self.settled.contains(&id.span.start) {
            self.bound(id);
        }
        walk::walk_binding_identifier(self, id);
    }
    fn visit_function(&mut self, function: &Function<'a>, flags: ScopeFlags) {
        if let Some(id) = &function.id
            && matches!(
                function.r#type,
                FunctionType::FunctionDeclaration | FunctionType::TSDeclareFunction
            )
        {
            self.bound(id);
            self.settled.insert(id.span.start);
        }
        walk::walk_function(self, function, flags);
    }
    fn visit_class(&mut self, class: &Class<'a>) {
        let name = class.id.as_ref().map(|id| id.name.as_str());
        let merging = name.filter(|_| class.r#type == ClassType::ClassDeclaration);
        self.open(merging, name, None);
        walk::walk_class(self, class);
    }
    fn visit_ts_interface_declaration(&mut self, interface: &TSInterfaceDeclaration<'a>) {
        let name = interface.id.name.as_str();
        self.open(Some(name), Some(name), None);
        walk::walk_ts_interface_declaration(self, interface);
    }
    fn visit_ts_enum_declaration(&mut self, declaration: &TSEnumDeclaration<'a>) {
        let name = declaration.id.name.as_str();
        self.open(Some(name), Some(name), None);
        walk::walk_ts_enum_declaration(self, declaration);
    }
    fn visit_ts_type_alias_declaration(&mut self, alias: &TSTypeAliasDeclaration<'a>) {
        let name = alias.id.name.as_str();
        let literal = match &alias.type_annotation {
            TSType::TSTypeLiteral(literal) => Some(literal.span),
            _ => None,
        };
        self.open(Some(name), Some(name), literal);
        walk::walk_ts_type_alias_declaration(self, alias);
    }
    fn visit_ts_namespace_declaration(&mut self, namespace: &TSNamespaceDeclaration<'a>) {
        let name = namespace.id.name.as_str();
        self.open(Some(name), Some(name), None);
        self.namespace_body = Some(self.containers.len() - 1);
        walk::walk_ts_namespace_declaration(self, namespace);
    }
    fn visit_ts_type_literal(&mut self, literal: &TSTypeLiteral<'a>) {
        let through = matches!(
            self.frames.last(),
            Some(Frame::Holder { literal: Some(direct), .. }) if *direct == literal.span
        );
        self.frames.push(if through {
            Frame::Through
        } else {
            Frame::Apart
        });
        walk::walk_ts_type_literal(self, literal);
    }
    fn visit_ts_type_parameter(&mut self, parameter: &TSTypeParameter<'a>) {
        self.settled.insert(parameter.name.span.start);
        walk::walk_ts_type_parameter(self, parameter);
    }
    fn visit_formal_parameter(&mut self, parameter: &FormalParameter<'a>) {
        if (parameter.accessibility.is_some() || parameter.readonly || parameter.r#override)
            && let BindingPattern::BindingIdentifier(id) = &parameter.pattern
        {
            self.member(id.name.as_str(), id.span, false);
            self.settled.insert(id.span.start);
        }
        walk::walk_formal_parameter(self, parameter);
    }
    fn visit_method_definition(&mut self, method: &MethodDefinition<'a>) {
        self.keyed(&method.key, method.key.is_computed(), method.r#static);
        walk::walk_method_definition(self, method);
    }
    fn visit_property_definition(&mut self, property: &PropertyDefinition<'a>) {
        self.keyed(&property.key, property.key.is_computed(), property.r#static);
        walk::walk_property_definition(self, property);
    }
    fn visit_accessor_property(&mut self, property: &AccessorProperty<'a>) {
        self.keyed(&property.key, property.key.is_computed(), property.r#static);
        walk::walk_accessor_property(self, property);
    }
    fn visit_ts_property_signature(&mut self, signature: &TSPropertySignature<'a>) {
        self.keyed(&signature.key, signature.key.is_computed(), false);
        walk::walk_ts_property_signature(self, signature);
    }
    fn visit_ts_method_signature(&mut self, signature: &TSMethodSignature<'a>) {
        self.keyed(&signature.key, signature.key.is_computed(), false);
        walk::walk_ts_method_signature(self, signature);
    }
    fn visit_ts_enum_member(&mut self, member: &TSEnumMember<'a>) {
        if let TSEnumMemberName::Identifier(name) = &member.id {
            self.member(name.name.as_str(), name.span, false);
        }
        walk::walk_ts_enum_member(self, member);
    }
    fn visit_import_declaration(&mut self, it: &ImportDeclaration<'a>) {
        self.imports += 1;
        walk::walk_import_declaration(self, it);
    }
    fn visit_ts_import_equals_declaration(&mut self, it: &TSImportEqualsDeclaration<'a>) {
        self.imports += 1;
        walk::walk_ts_import_equals_declaration(self, it);
    }
    fn leave_node(&mut self, kind: AstKind<'a>) {
        match kind {
            AstKind::Class(_)
            | AstKind::TSInterfaceDeclaration(_)
            | AstKind::TSEnumDeclaration(_)
            | AstKind::TSTypeAliasDeclaration(_)
            | AstKind::TSNamespaceDeclaration(_)
            | AstKind::TSTypeLiteral(_) => {
                self.frames.pop();
            }
            AstKind::ImportDeclaration(_) | AstKind::TSImportEqualsDeclaration(_) => {
                self.imports -= 1;
            }
            _ => {}
        }
    }
}
