use code_contract::SymbolKind;
use oxc::ast::ast::{
    Argument, BindingPattern, Class, ClassElement, Declaration, Decorator, Expression, Function, TSType,
    TSTypeAliasDeclaration, TSTypeName, VariableDeclaration,
};
use oxc::ast_visit::Visit;
use oxc::span::Span;

use super::{Bindings, Item, Mark, Reader, Shape, Site, byte, method_kind, property_shape, static_key};

/// The name that an expression ends in: `Base`, or `Base` of `module.Base`.
fn named_by(expression: &Expression<'_>) -> Option<Span> {
    match expression {
        Expression::Identifier(name) => Some(name.span),
        Expression::StaticMemberExpression(member) => Some(member.property.span),
        _ => None,
    }
}

pub(super) fn last_name(name: &TSTypeName<'_>) -> Option<Span> {
    match name {
        TSTypeName::IdentifierReference(name) => Some(name.span),
        TSTypeName::QualifiedName(name) => Some(name.right.span),
        TSTypeName::ThisExpression(_) => None,
    }
}

impl Reader<'_> {
    pub(super) fn declaration(&mut self, declaration: &Declaration<'_>, outer: Option<Span>, into: &mut Vec<Item>) {
        match declaration {
            Declaration::VariableDeclaration(variables) => self.variables(variables, outer, into),
            Declaration::FunctionDeclaration(function) => self.function(function, outer, into),
            Declaration::ClassDeclaration(class) => self.class(class, outer, into),
            other => self.type_declaration(other, outer, into),
        }
    }

    /// A declaration of TypeScript alone: a type alias, an interface, an enum or a namespace.
    fn type_declaration(&mut self, declaration: &Declaration<'_>, outer: Option<Span>, into: &mut Vec<Item>) {
        match declaration {
            Declaration::TSTypeAliasDeclaration(alias) => self.type_alias(alias, outer, into),
            Declaration::TSInterfaceDeclaration(interface) => {
                self.interface(interface, outer, into);
            }
            Declaration::TSEnumDeclaration(declaration) => {
                self.enumeration(declaration, outer, into);
            }
            Declaration::TSNamespaceDeclaration(namespace) => {
                self.namespace(namespace, outer, into);
            }
            _ => {}
        }
    }

    /// A type alias; the members of a type literal are its members.
    fn type_alias(&self, alias: &TSTypeAliasDeclaration<'_>, outer: Option<Span>, into: &mut Vec<Item>) {
        let members = match &alias.type_annotation {
            TSType::TSTypeLiteral(literal) => self.signatures(&literal.members),
            _ => Vec::new(),
        };
        let shape = Shape::of(SymbolKind::TypeAlias, alias.span, outer, None);
        into.push(self.item(alias.id.name.as_str(), alias.id.span, shape, members));
    }

    /// Every name that one `const`, `let` or `var` binds, each with the whole statement.
    fn variables(&self, variables: &VariableDeclaration<'_>, outer: Option<Span>, into: &mut Vec<Item>) {
        for declarator in &variables.declarations {
            // `const run = () => {}` declares a function: a caller is its holder.
            let function = declarator
                .init
                .as_ref()
                .is_some_and(Expression::is_function);
            let kind = if function {
                SymbolKind::Function
            } else {
                SymbolKind::Variable
            };
            let shape = Shape::of(kind, variables.span, outer, None);
            let mut names = Bindings::default();
            names.visit_binding_pattern(&declarator.id);
            for (name, span) in names.found {
                into.push(self.item(&name, span, shape, Vec::new()));
            }
        }
    }

    pub(super) fn function(&self, function: &Function<'_>, outer: Option<Span>, into: &mut Vec<Item>) {
        let Some(id) = &function.id else { return };
        let body = function.body.as_ref().map(|body| body.span.start);
        let shape = Shape::of(SymbolKind::Function, function.span, outer, body);
        into.push(self.item(id.name.as_str(), id.span, shape, Vec::new()));
    }

    pub(super) fn class(&mut self, class: &Class<'_>, outer: Option<Span>, into: &mut Vec<Item>) {
        let Some(id) = &class.id else { return };
        let mut members = Vec::new();
        for element in &class.body.body {
            self.class_member(element, byte(id.span.start), &mut members);
        }
        members.sort_by_key(|member| member.start);
        let declarations: Vec<_> = std::iter::once(byte(id.span.start))
            .chain(members.iter().map(|member| member.start))
            .collect();
        self.note_decorators(&declarations, &class.decorators, Site::Type);
        if class.heritage.is_some() || !class.implements.is_empty() {
            self.outline
                .heritage
                .insert(byte(id.span.start), vec![None]);
        }
        let extended = class
            .heritage
            .iter()
            .filter_map(|heritage| named_by(&heritage.expression));
        let implemented = class
            .implements
            .iter()
            .filter_map(|implemented| last_name(&implemented.expression));
        self.note_bases(id.span, extended.chain(implemented));
        let shape = Shape::of(
            SymbolKind::Class,
            class.span,
            outer,
            Some(class.body.span.start),
        );
        into.push(self.item(id.name.as_str(), id.span, shape, members));
    }

    pub(super) fn note_bases(&mut self, name: Span, bases: impl Iterator<Item = Span>) {
        let bases: Vec<_> = bases.map(|base| byte(base.start)..byte(base.end)).collect();
        if !bases.is_empty() {
            self.outline.bases.insert(byte(name.start), bases);
        }
    }

    /// The members that one element of a class body declares: a method, a property or an
    /// accessor with a static name, or the parameter properties of a constructor.
    fn class_member(&mut self, element: &ClassElement<'_>, class: usize, into: &mut Vec<Item>) {
        let (shape, decorators) = match element {
            ClassElement::MethodDefinition(method) => {
                let decorators: Vec<_> = method
                    .decorators
                    .iter()
                    .chain(
                        method
                            .value
                            .params
                            .items
                            .iter()
                            .flat_map(|parameter| parameter.decorators.iter()),
                    )
                    .collect();
                let body = method.value.body.as_ref().map(|body| body.span.start);
                let Some(kind) = method_kind(method.kind) else {
                    self.note_decorators(&[class], decorators.iter().copied(), Site::Member);
                    self.parameter_properties(&method.value, into);
                    return;
                };
                (Shape::member(kind, method.span, body), decorators)
            }
            ClassElement::PropertyDefinition(it) => (property_shape(it.span), it.decorators.iter().collect()),
            ClassElement::AccessorProperty(it) => (property_shape(it.span), it.decorators.iter().collect()),
            _ => return,
        };
        self.note_decorators(&[class], decorators.iter().copied(), Site::Member);
        if let Some((name, span)) = element
            .property_key()
            .and_then(|key| static_key(key, element.computed()))
        {
            self.note_decorators(
                &[byte(span.start)],
                decorators.iter().copied(),
                Site::Member,
            );
            into.push(self.item(name, span, shape, Vec::new()));
        }
    }

    fn note_decorators<'d>(
        &mut self,
        declarations: &[usize],
        decorators: impl IntoIterator<Item = &'d Decorator<'d>>,
        site: Site,
    ) {
        let decorators: Vec<_> = decorators.into_iter().collect();
        let at: Vec<_> = decorators
            .iter()
            .map(|decorator| byte(decorator.span.start))
            .collect();
        for decorator in decorators {
            self.outline
                .marks
                .insert(byte(decorator.span.start), mark(decorator, site));
        }
        for declaration in declarations {
            self.outline
                .decorators
                .entry(*declaration)
                .or_default()
                .extend(&at);
        }
    }

    /// The parameters of a constructor that declare members: `constructor(private depth: number)`.
    fn parameter_properties(&mut self, constructor: &Function<'_>, into: &mut Vec<Item>) {
        for parameter in &constructor.params.items {
            if (parameter.accessibility.is_some() || parameter.readonly || parameter.r#override)
                && let BindingPattern::BindingIdentifier(id) = &parameter.pattern
            {
                self.note_decorators(&[byte(id.span.start)], &parameter.decorators, Site::Member);
                let shape = Shape::member(SymbolKind::Property, parameter.span, None);
                into.push(self.item(id.name.as_str(), id.span, shape, Vec::new()));
            }
        }
    }
}

/// How a decorator is written: the identifier it names or calls, and whether its first argument is
/// a string.
fn mark(decorator: &Decorator<'_>, site: Site) -> Mark {
    let (callee, first) = match &decorator.expression {
        Expression::CallExpression(call) => (&call.callee, call.arguments.first()),
        other => (other, None),
    };
    let name = match callee {
        Expression::Identifier(identifier) => Some(identifier.name.to_string()),
        _ => None,
    };
    Mark { site, name, module: None, literal: matches!(first, Some(Argument::StringLiteral(_))) }
}
