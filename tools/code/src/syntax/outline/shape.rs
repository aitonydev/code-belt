use code_contract::SymbolKind;
use oxc::ast::ast::{MethodDefinitionKind, TSMethodSignatureKind};
use oxc::span::Span;

/// What a declaration is, apart from its name and its members.
#[derive(Clone, Copy)]
pub(super) struct Shape {
    pub(super) kind: SymbolKind,
    /// The whole declaration, from its `export` when it has one.
    pub(super) node: Span,
    /// Where its body starts: its head ends there.
    pub(super) body: Option<u32>,
    pub(super) exported: bool,
}

impl Shape {
    /// A declaration at the top of a file or a namespace; `outer` is its `export` statement.
    pub(super) fn of(kind: SymbolKind, own: Span, outer: Option<Span>, body: Option<u32>) -> Self {
        Self { kind, node: outer.unwrap_or(own), body, exported: outer.is_some() }
    }

    /// A member: it is exported when its holder is, which `item` decides.
    pub(super) const fn member(kind: SymbolKind, node: Span, body: Option<u32>) -> Self {
        Self { kind, node, body, exported: false }
    }
}

/// The shape of a property or an accessor of a class.
pub(super) const fn property_shape(node: Span) -> Shape {
    Shape::member(SymbolKind::Property, node, None)
}

/// The kind of a method of a class. A constructor declares no member by its name.
pub(super) const fn method_kind(kind: MethodDefinitionKind) -> Option<SymbolKind> {
    match kind {
        MethodDefinitionKind::Constructor => None,
        MethodDefinitionKind::Method => Some(SymbolKind::Method),
        MethodDefinitionKind::Get => Some(SymbolKind::Getter),
        MethodDefinitionKind::Set => Some(SymbolKind::Setter),
    }
}

/// The kind of a method of an interface or an object type.
pub(super) const fn signature_kind(kind: TSMethodSignatureKind) -> SymbolKind {
    match kind {
        TSMethodSignatureKind::Method => SymbolKind::Method,
        TSMethodSignatureKind::Get => SymbolKind::Getter,
        TSMethodSignatureKind::Set => SymbolKind::Setter,
    }
}
