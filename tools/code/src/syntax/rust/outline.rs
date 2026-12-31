//! The outline of Rust source: the declarations outside the bodies of functions, with the members
//! of each struct, enum, trait, implementation and module. rust-analyzer builds the outline of its
//! protocol from its syntax tree alone, so its parser gives the same declarations without a server.

use code_contract::{DeclarationSources, SymbolKind, SyntaxReason};
use ra_ap_syntax::{
    AstNode, Edition, Preorder, RustLanguage, SyntaxNode, TextRange, WalkEvent,
    ast::{self, HasAttrs, HasGenericParams, HasName},
    match_ast,
};

use crate::syntax::outline::{Item, Outline, syntax_source};

use super::{edition, parse};

/// The outline of a file waits for no server, so none is ready when it is read.
const REASON: SyntaxReason = SyntaxReason::SemanticProviderNotReady;

/// The outline of a Rust text. `None`: the text does not parse.
pub(crate) fn outline(text: &str) -> Option<Outline> {
    let tree = parse(text)?;
    let file = edition::parse_as(text, Edition::CURRENT).tree();
    Some(Outline {
        items: items(file.syntax(), text),
        re_exports: super::re_exports(tree.root_node(), text, REASON),
        ..Outline::default()
    })
}

/// A declaration that the walk has entered, with the members that it found so far.
struct Open {
    node: SyntaxNode,
    declared: Declared,
    members: Vec<Item>,
}

fn items(root: &SyntaxNode, text: &str) -> Vec<Item> {
    let mut found = Vec::new();
    let mut open: Vec<Open> = Vec::new();
    let mut walk = root.preorder();
    while let Some(event) = walk.next() {
        match event {
            WalkEvent::Enter(node) => open.extend(entered(node, &mut walk)),
            WalkEvent::Leave(node) => {
                if let Some(ended) = open.pop_if(|last| last.node == node) {
                    let holder = open.last_mut().map_or(&mut found, |last| &mut last.members);
                    holder.extend(ended.into_items(text));
                }
            }
        }
    }
    found
}

/// The declaration that a node opens. What the body of a function declares is local to it, so the
/// walk goes past it.
fn entered(node: SyntaxNode, walk: &mut Preorder<RustLanguage>) -> Option<Open> {
    let declared = declared(&node)?;
    if ast::Fn::can_cast(node.kind()) {
        walk.skip_subtree();
    }
    Some(Open { node, declared, members: Vec::new() })
}

impl Open {
    /// The declaration as one item. An implementation for a type without a name still declares its
    /// members.
    fn into_items(self, text: &str) -> Vec<Item> {
        let Some(name) = self.declared.name else {
            return self.members;
        };
        let node = self.node.text_range();
        let mut item = Item::from_bytes(
            text,
            bytes(name),
            self.declared.kind,
            head(&text[node]),
            bytes(node),
            self.members,
        );
        item.exported = is_public(text, bytes(name).start);
        item.tags = self
            .declared
            .deprecated
            .then(|| "deprecated".to_owned())
            .into_iter()
            .collect();
        item.sources = Some(sources(self.declared.detail.is_some()));
        item.detail = self.declared.detail;
        vec![item]
    }
}

/// What a node of the syntax tree declares.
struct Declared {
    name: Option<TextRange>,
    kind: SymbolKind,
    detail: Option<String>,
    deprecated: bool,
}

fn declared(node: &SyntaxNode) -> Option<Declared> {
    match_ast! {
        match node {
            ast::Fn(it) => named(&it, function_kind(&it), Some(function_detail(&it))),
            ast::Struct(it) => named(&it, SymbolKind::Struct, None),
            ast::Union(it) => named(&it, SymbolKind::Struct, None),
            ast::Enum(it) => named(&it, SymbolKind::Enum, None),
            ast::Variant(it) => named(&it, SymbolKind::EnumMember, None),
            ast::Trait(it) => named(&it, SymbolKind::Trait, None),
            ast::Module(it) => named(&it, SymbolKind::Namespace, None),
            ast::Macro(it) => named(&it, SymbolKind::Function, None),
            ast::TypeAlias(it) => named(&it, SymbolKind::TypeAlias, it.ty().map(|ty| on_one_line(ty.syntax()))),
            ast::RecordField(it) => named(&it, SymbolKind::Property, it.ty().map(|ty| on_one_line(ty.syntax()))),
            ast::Const(it) => named(&it, SymbolKind::Variable, it.ty().map(|ty| on_one_line(ty.syntax()))),
            ast::Static(it) => named(&it, SymbolKind::Variable, it.ty().map(|ty| on_one_line(ty.syntax()))),
            ast::Impl(it) => Some(Declared {
                name: type_name(it.self_ty()?),
                kind: SymbolKind::Implementation,
                detail: None,
                deprecated: false,
            }),
            _ => None,
        }
    }
}

fn named<N: HasName + HasAttrs>(node: &N, kind: SymbolKind, detail: Option<String>) -> Option<Declared> {
    Some(Declared {
        name: Some(node.name()?.syntax().text_range()),
        kind,
        detail,
        deprecated: node
            .attrs()
            .any(|attr| attr.simple_name().as_deref() == Some("deprecated")),
    })
}

/// A function that takes `self` is a method; any other is called by its path.
fn function_kind(function: &ast::Fn) -> SymbolKind {
    function
        .param_list()
        .and_then(|list| list.self_param())
        .map_or(SymbolKind::Function, |_| SymbolKind::Method)
}

/// The type of a function: its generic parameters, its parameters and its result.
fn function_detail(function: &ast::Fn) -> String {
    let part = |node: Option<&SyntaxNode>| node.map_or_default(on_one_line);
    let result = function
        .ret_type()
        .map(|result| format!(" {}", on_one_line(result.syntax())));
    format!(
        "fn{}{}{}",
        part(function.generic_param_list().as_ref().map(AstNode::syntax)),
        part(function.param_list().as_ref().map(AstNode::syntax)),
        result.unwrap_or_default()
    )
}

/// The name of the type that an implementation is for, without its path or its arguments.
fn type_name(of: ast::Type) -> Option<TextRange> {
    match of {
        ast::Type::PathType(of) => Some(of.path()?.segment()?.name_ref()?.syntax().text_range()),
        ast::Type::RefType(of) => type_name(of.ty()?),
        _ => None,
    }
}

fn on_one_line(node: &SyntaxNode) -> String {
    node.text()
        .to_string()
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// The head of a declaration on one line: from its first attribute to its body.
fn head(declaration: &str) -> String {
    let undocumented = declaration
        .lines()
        .skip_while(|line| line.trim_start().starts_with("///"))
        .collect::<Vec<_>>()
        .join("\n");
    undocumented
        .split('{')
        .next()
        .unwrap_or_default()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Whether the line that names a declaration starts with `pub`. One with a narrower visibility,
/// such as `pub(crate)`, is not exported.
fn is_public(text: &str, name: usize) -> bool {
    text[..name]
        .rsplit('\n')
        .next()
        .is_some_and(|line| line.trim_start().starts_with("pub "))
}

fn sources(detail: bool) -> DeclarationSources {
    let source = syntax_source(REASON);
    DeclarationSources {
        name: source,
        kind: source,
        tags: source,
        span: source,
        signature: source,
        detail: detail.then_some(source),
        exported: source,
        lines: source,
    }
}

fn bytes(range: TextRange) -> std::ops::Range<usize> {
    range.into()
}

#[cfg(test)]
#[path = "outline_tests.rs"]
mod tests;
