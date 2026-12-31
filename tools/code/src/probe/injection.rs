//! String tokens of `NestJS` decorators. No binding is guessed when a local name can be shadowed.

use std::collections::BTreeMap;

use code_contract::WorkspacePath;
use oxc::allocator::Allocator;
use oxc::ast::ast::{
    Argument, BindingIdentifier, Decorator, Expression, ImportDeclaration, ImportDeclarationSpecifier, ImportOrExportKind,
};
use oxc::ast_visit::{Visit, walk};
use oxc::parser::Parser;
use oxc::span::Span;

#[derive(Clone, Copy, Eq, PartialEq)]
enum Form {
    Function,
    Namespace,
}

struct Call {
    alias: String,
    form: Form,
    token: Option<String>,
    span: Span,
}

pub(crate) enum Finding {
    Token(String),
    Unknown(&'static str),
}

pub(crate) struct Site {
    pub(crate) range: (usize, usize),
    pub(crate) finding: Finding,
}

#[derive(Default)]
struct Seen {
    imported: BTreeMap<String, Form>,
    bindings: BTreeMap<String, u32>,
    calls: Vec<Call>,
}

pub(crate) fn read(file: &WorkspacePath, text: &str) -> Option<Vec<Site>> {
    let source = crate::syntax::script_type(file.as_str())?;
    let allocator = Allocator::default();
    let parsed = Parser::new(&allocator, text, source).parse();
    if !parsed.diagnostics.is_empty() {
        return None;
    }
    let mut seen = Seen::default();
    seen.visit_program(&parsed.program);
    Some(seen.sites())
}

impl Seen {
    fn sites(self) -> Vec<Site> {
        self.calls
            .into_iter()
            .filter_map(|call| {
                if self.imported.get(&call.alias) != Some(&call.form) {
                    return None;
                }
                let finding = match (self.bindings.get(&call.alias), call.token) {
                    (Some(1), Some(token)) => Finding::Token(token),
                    (Some(1), None) => Finding::Unknown("the decorator's token is not a string literal"),
                    _ => Finding::Unknown("the imported decorator name has another binding in this file"),
                };
                let start = usize::try_from(call.span.start).ok()?;
                let end = usize::try_from(call.span.end).ok()?;
                Some(Site { range: (start, end), finding })
            })
            .collect()
    }
}

impl<'a> Visit<'a> for Seen {
    fn visit_import_declaration(&mut self, import: &ImportDeclaration<'a>) {
        if import.source.value.as_str() == Some("@nestjs/common") && import.import_kind == ImportOrExportKind::Value {
            self.imported
                .extend(import.specifiers.iter().flatten().filter_map(nest_binding));
        }
        walk::walk_import_declaration(self, import);
    }

    fn visit_binding_identifier(&mut self, id: &BindingIdentifier<'a>) {
        let count = self
            .bindings
            .entry(id.name.as_str().to_owned())
            .or_default();
        *count = count.saturating_add(1);
        walk::walk_binding_identifier(self, id);
    }

    fn visit_decorator(&mut self, decorator: &Decorator<'a>) {
        self.calls.extend(call_of(decorator));
        walk::walk_decorator(self, decorator);
    }
}

fn nest_binding(specifier: &ImportDeclarationSpecifier<'_>) -> Option<(String, Form)> {
    match specifier {
        ImportDeclarationSpecifier::ImportSpecifier(named)
            if named.import_kind == ImportOrExportKind::Value && named.imported.name().as_str() == "Inject" =>
        {
            Some((named.local.name.as_str().to_owned(), Form::Function))
        }
        ImportDeclarationSpecifier::ImportNamespaceSpecifier(namespace) => {
            Some((namespace.local.name.as_str().to_owned(), Form::Namespace))
        }
        _ => None,
    }
}

fn call_of(decorator: &Decorator<'_>) -> Option<Call> {
    let Expression::CallExpression(call) = &decorator.expression else {
        return None;
    };
    let (alias, form) = match &call.callee {
        Expression::Identifier(name) => (name.name.as_str(), Form::Function),
        Expression::StaticMemberExpression(member) if member.property.name.as_str() == "Inject" => {
            let Expression::Identifier(object) = &member.object else {
                return None;
            };
            (object.name.as_str(), Form::Namespace)
        }
        _ => return None,
    };
    let token = match call.arguments.first()? {
        Argument::StringLiteral(literal) => literal.value.as_str(),
        Argument::TemplateLiteral(literal) if literal.expressions.is_empty() => {
            literal.quasis.first()?.value.cooked.as_ref()?.as_str()
        }
        _ => None,
    };
    Some(Call { alias: alias.to_owned(), form, token: token.map(str::to_owned), span: decorator.span })
}
