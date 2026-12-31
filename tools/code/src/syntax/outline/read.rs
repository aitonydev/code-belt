use code_contract::SymbolKind;
use oxc::ast::ast::{
    AssignmentTarget, BindingIdentifier, ExportDefaultDeclaration, ExportDefaultDeclarationKind, ExportSpecifier, Expression,
    ImportDeclaration, ImportDeclarationSpecifier, ImportOrExportKind, Statement, TSImportEqualsDeclaration,
};
use oxc::span::{GetSpan, Span};

use super::{Import, Item, ReExport, Reader, Shape, byte};

impl Reader<'_> {
    /// A statement that declares: it adds items. Every other statement is read as a `CommonJS`
    /// assignment and as a link to another module.
    pub(super) fn statement(&mut self, statement: &Statement<'_>, into: &mut Vec<Item>) {
        match statement {
            Statement::ExportDeclaration(export) => {
                self.declaration(&export.declaration, Some(export.span), into);
            }
            Statement::ExportDefaultDeclaration(export) => self.export_default(export, into),
            other => {
                if let Some(declaration) = other.as_declaration() {
                    self.declaration(declaration, None, into);
                } else {
                    self.assigned(other, into);
                    self.link(other);
                }
            }
        }
    }

    /// A statement that links the file to another module: an import, an export list, a
    /// re-export.
    pub(super) fn link(&mut self, statement: &Statement<'_>) {
        match statement {
            Statement::ImportDeclaration(import) => self.import(import),
            Statement::TSImportEqualsDeclaration(import) => self.import_equals(import),
            other => self.export_link(other),
        }
    }

    /// `import name = require("module")` or `import name = Other.Name`.
    fn import_equals(&mut self, import: &TSImportEqualsDeclaration<'_>) {
        let reference = import.module_reference.span();
        let from = self.slice(reference.start, reference.end).to_owned();
        let type_only = import.import_kind == ImportOrExportKind::Type;
        self.imported(&import.id, Some("=".to_owned()), &from, type_only);
    }

    /// A statement that exports names without declaring them: an export list or a re-export.
    fn export_link(&mut self, statement: &Statement<'_>) {
        match statement {
            Statement::ExportNamedDeclaration(export) => self.export_list(&export.specifiers),
            Statement::TSExportAssignment(export) => self.export_value(&export.expression, "="),
            Statement::ExportFromDeclaration(export) => {
                for specifier in &export.specifiers {
                    let name = specifier.exported.name();
                    let original = specifier.local.name();
                    self.re_export(
                        name.as_str(),
                        original.as_str(),
                        specifier.exported.span(),
                        export.source.span,
                    );
                }
            }
            Statement::ExportAllDeclaration(export) => {
                let (name, original, span) = export.exported.as_ref().map_or_else(
                    || ("*".to_owned(), "*".to_owned(), export.span),
                    |exported| {
                        let name = exported.name().as_str().to_owned();
                        (name.clone(), name, exported.span())
                    },
                );
                self.re_export(&name, &original, span, export.source.span);
            }
            _ => {}
        }
    }

    fn export_list(&mut self, specifiers: &[ExportSpecifier<'_>]) {
        for specifier in specifiers {
            let local = specifier.local.name();
            self.exported_names.insert(local.as_str().to_owned());
            self.renamed(local.as_str(), specifier.exported.name().as_str());
        }
    }

    /// `export = value`, whose importers give it a name of their own.
    fn export_value(&mut self, value: &Expression<'_>, exported: &str) {
        if let Expression::Identifier(local) = value {
            self.renamed(local.name.as_str(), exported);
        }
    }

    fn import(&mut self, import: &ImportDeclaration<'_>) {
        let from = self.module(import.source.span).to_owned();
        let type_only = import.import_kind == ImportOrExportKind::Type;
        for specifier in import.specifiers.iter().flatten() {
            let (local, imported) = match specifier {
                ImportDeclarationSpecifier::ImportSpecifier(it) => {
                    let imported = it.imported.name();
                    let renamed = imported.as_str() != it.local.name.as_str();
                    (&it.local, renamed.then(|| imported.as_str().to_owned()))
                }
                ImportDeclarationSpecifier::ImportDefaultSpecifier(it) => (&it.local, Some("default".to_owned())),
                ImportDeclarationSpecifier::ImportNamespaceSpecifier(it) => (&it.local, Some("*".to_owned())),
            };
            self.imported(local, imported, &from, type_only);
        }
    }

    fn imported(&mut self, local: &BindingIdentifier<'_>, imported: Option<String>, from: &str, type_only: bool) {
        self.outline.imports.push(Import {
            local: local.name.as_str().to_owned(),
            start: byte(local.span.start),
            end: byte(local.span.end),
            imported,
            from: from.to_owned(),
            type_only,
        });
    }

    fn re_export(&mut self, name: &str, original: &str, span: Span, source: Span) {
        let from = self.module(source).to_owned();
        self.outline.re_exports.push(ReExport {
            name: name.to_owned(),
            original: original.to_owned(),
            start: byte(span.start),
            end: byte(span.end),
            from,
            sources: None,
        });
    }

    /// `export default` of a declaration with a name. A default expression declares nothing.
    fn export_default(&mut self, export: &ExportDefaultDeclaration<'_>, into: &mut Vec<Item>) {
        let outer = Some(export.span);
        let before = into.len();
        match &export.declaration {
            ExportDefaultDeclarationKind::FunctionDeclaration(function) => {
                self.function(function, outer, into);
            }
            ExportDefaultDeclarationKind::ClassDeclaration(class) => self.class(class, outer, into),
            ExportDefaultDeclarationKind::TSInterfaceDeclaration(interface) => {
                self.interface(interface, outer, into);
            }
            ExportDefaultDeclarationKind::Identifier(local) => self.renamed(local.name.as_str(), "default"),
            _ => {}
        }
        for item in into.iter().skip(before) {
            self.renamed(&item.name, "default");
        }
    }

    fn renamed(&mut self, local: &str, exported: &str) {
        if local != exported {
            self.outline
                .renamed
                .push((local.to_owned(), exported.to_owned()));
        }
    }

    /// A `CommonJS` declaration by assignment: `exports.name = …` or `module.exports.name = …`
    /// exports a name, and `Holder.prototype.name = …` adds a method to a declaration of the file.
    fn assigned(&self, statement: &Statement<'_>, into: &mut Vec<Item>) {
        let Some(Assigned { name, at, node, kind, holder, .. }) = assigned(statement) else {
            return;
        };
        match holder {
            Holder::Exports => {
                let mut item = self.item(name, at, Shape::of(kind, node, None, None), Vec::new());
                item.exported = true;
                into.push(item);
            }
            Holder::Prototype(holder) => {
                let method = self.item(
                    name,
                    at,
                    Shape::member(SymbolKind::Method, node, None),
                    Vec::new(),
                );
                if let Some(held) = into.iter_mut().find(|item| item.name == holder) {
                    held.members.push(method);
                }
            }
        }
    }
}

/// What one assignment of a `CommonJS` module declares.
pub(in crate::syntax) struct Assigned<'s> {
    pub(in crate::syntax) name: &'s str,
    pub(in crate::syntax) at: Span,
    node: Span,
    kind: SymbolKind,
    pub(in crate::syntax) holder: Holder<'s>,
    /// The name of the function expression that is assigned, when it is the assigned name too:
    /// `exports.parse = function parse() {}`.
    pub(in crate::syntax) function: Option<Span>,
}

/// Where an assignment puts its name: on the exports object, or on the prototype of a declaration.
pub(in crate::syntax) enum Holder<'s> {
    Exports,
    Prototype(&'s str),
}

pub(in crate::syntax) fn assigned<'s>(statement: &'s Statement<'_>) -> Option<Assigned<'s>> {
    let Statement::ExpressionStatement(statement) = statement else {
        return None;
    };
    let Expression::AssignmentExpression(assignment) = &statement.expression else {
        return None;
    };
    let AssignmentTarget::StaticMemberExpression(target) = &assignment.left else {
        return None;
    };
    let kind = if assignment.right.is_function() {
        SymbolKind::Function
    } else {
        SymbolKind::Variable
    };
    let holder = holder_of(&target.object)?;
    let function = match &assignment.right {
        Expression::FunctionExpression(function) => function
            .id
            .as_ref()
            .filter(|id| id.name == target.property.name)
            .map(|id| id.span),
        _ => None,
    };
    Some(Assigned {
        name: target.property.name.as_str(),
        at: target.property.span,
        node: statement.span,
        kind,
        holder,
        function,
    })
}

impl Holder<'_> {
    /// The name of what holds the assigned name: `exports`, or the declaration of the prototype.
    pub(in crate::syntax) const fn name(&self) -> &str {
        match self {
            Self::Exports => "exports",
            Self::Prototype(holder) => holder,
        }
    }
}

/// `exports`, `module.exports` or `Name.prototype`.
fn holder_of<'s>(object: &'s Expression<'_>) -> Option<Holder<'s>> {
    match object {
        Expression::Identifier(name) => (name.name == "exports").then_some(Holder::Exports),
        Expression::StaticMemberExpression(member) => match (&member.object, member.property.name.as_str()) {
            (Expression::Identifier(module), "exports") if module.name == "module" => Some(Holder::Exports),
            (Expression::Identifier(holder), "prototype") => Some(Holder::Prototype(holder.name.as_str())),
            _ => None,
        },
        _ => None,
    }
}
