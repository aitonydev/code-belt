use code_contract::SymbolKind;
use oxc::ast::ast::{
    TSEnumDeclaration, TSInterfaceDeclaration, TSNamespaceDeclaration, TSNamespaceDeclarationBody, TSSignature,
};
use oxc::span::{GetSpan, Span};

use super::declarations::last_name;
use super::{Item, Reader, Shape, signature_kind, static_key};

impl Reader<'_> {
    pub(super) fn interface(&mut self, interface: &TSInterfaceDeclaration<'_>, outer: Option<Span>, into: &mut Vec<Item>) {
        let extended = interface
            .extends
            .iter()
            .filter_map(|extended| last_name(&extended.type_name));
        self.note_bases(interface.id.span, extended);
        let members = self.signatures(&interface.body.body);
        let body = Some(interface.body.span.start);
        let shape = Shape::of(SymbolKind::Interface, interface.span, outer, body);
        into.push(self.item(
            interface.id.name.as_str(),
            interface.id.span,
            shape,
            members,
        ));
    }

    pub(super) fn enumeration(&self, declaration: &TSEnumDeclaration<'_>, outer: Option<Span>, into: &mut Vec<Item>) {
        let members = declaration.body.members.iter().map(|member| {
            let span = member.id.span();
            let name = self.slice(span.start, span.end).trim_matches(['\'', '"']);
            let shape = Shape::member(SymbolKind::EnumMember, member.span, None);
            self.item(name, span, shape, Vec::new())
        });
        let body = Some(declaration.body.span.start);
        let shape = Shape::of(SymbolKind::Enum, declaration.span, outer, body);
        let id = &declaration.id;
        into.push(self.item(id.name.as_str(), id.span, shape, members.collect()));
    }

    pub(super) fn signatures(&self, signatures: &[TSSignature<'_>]) -> Vec<Item> {
        let member = |signature: &TSSignature<'_>| {
            let (key, computed, kind, node) = match signature {
                TSSignature::TSPropertySignature(it) => (&it.key, it.key.is_computed(), SymbolKind::Property, it.span),
                TSSignature::TSMethodSignature(it) => (
                    &it.key,
                    it.key.is_computed(),
                    signature_kind(it.kind),
                    it.span,
                ),
                _ => return None,
            };
            let (name, span) = static_key(key, computed)?;
            Some(self.item(name, span, Shape::member(kind, node, None), Vec::new()))
        };
        signatures.iter().filter_map(member).collect()
    }

    pub(super) fn namespace(&mut self, namespace: &TSNamespaceDeclaration<'_>, outer: Option<Span>, into: &mut Vec<Item>) {
        let mut members = Vec::new();
        let body = match &namespace.body {
            TSNamespaceDeclarationBody::TSModuleBlock(block) => {
                for statement in &block.body {
                    self.statement(statement, &mut members);
                }
                Some(block.span.start)
            }
            TSNamespaceDeclarationBody::TSNamespaceDeclaration(inner) => {
                self.namespace(inner, None, &mut members);
                None
            }
        };
        let shape = Shape::of(SymbolKind::Namespace, namespace.span, outer, body);
        into.push(self.item(
            namespace.id.name.as_str(),
            namespace.id.span,
            shape,
            members,
        ));
    }
}
