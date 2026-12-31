//! The module requests of one TypeScript or JavaScript file: static statements, dynamic imports,
//! `CommonJS` `require` calls and `import x = require()` declarations, each with its byte range.

use std::ops::Range;

use code_contract::ModuleEdgeKind;
use oxc::ast::{
    AstKind,
    ast::{
        Argument, BindingIdentifier, CallExpression, Expression, ImportExpression, NewExpression, TSImportEqualsDeclaration,
        TSModuleReference,
    },
};
use oxc::ast_visit::Visit;
use oxc::span::{GetSpan, SourceType, Span as OxcSpan};

/// One place in a file that requests another module.
pub(super) struct Request {
    specifier: Option<String>,
    range: Range<usize>,
    kind: ModuleEdgeKind,
    require: bool,
}

impl Request {
    pub(super) fn statement(source: &str, site: &oxc::syntax::module_record::RequestedModule) -> Self {
        Self {
            specifier: Some(source.to_owned()),
            range: byte_range(site.span),
            kind: static_kind(site.is_type, site.is_import),
            require: false,
        }
    }

    pub(super) const fn range(&self) -> &Range<usize> {
        &self.range
    }

    pub(super) fn specifier(&self) -> Option<&str> {
        self.specifier.as_deref()
    }

    pub(super) const fn kind(&self) -> ModuleEdgeKind {
        self.kind
    }

    pub(super) const fn is_require(&self) -> bool {
        self.require
    }

    /// The specifier when this request names a module; a `require` that the file binds itself
    /// names none.
    pub(super) fn name(&self, require_binding: bool) -> Option<&str> {
        self.specifier()
            .filter(|_| !self.require || !require_binding)
    }

    fn dynamic(import: &ImportExpression<'_>) -> Self {
        Self {
            specifier: match &import.source {
                Expression::StringLiteral(literal) => literal.value.as_str().map(str::to_owned),
                _ => None,
            },
            range: byte_range(import.source.span()),
            kind: ModuleEdgeKind::DynamicImport,
            require: false,
        }
    }

    fn required(call: &CallExpression<'_>) -> Option<Self> {
        call.callee.is_specific_id("require").then(|| Self {
            specifier: call
                .common_js_require()
                .and_then(|name| name.value.as_str())
                .map(str::to_owned),
            range: byte_range(call.arguments.first().map_or(call.span, GetSpan::span)),
            kind: ModuleEdgeKind::Import,
            require: true,
        })
    }

    /// A script that `new URL("./worker.ts", import.meta.url)` names, as a web worker is started. A
    /// URL of an asset, such as an image, requests no module.
    fn script_url(created: &NewExpression<'_>) -> Option<Self> {
        let [
            Argument::StringLiteral(path),
            Argument::StaticMemberExpression(base),
        ] = created.arguments.as_slice()
        else {
            return None;
        };
        let beside_this_file = created.callee.is_specific_id("URL")
            && base.property.name == "url"
            && matches!(base.object, Expression::ImportMeta(_));
        let specifier = path.value.as_str()?;
        let script = SourceType::from_path(specifier).is_ok();
        (beside_this_file && script).then(|| Self {
            specifier: Some(if specifier.starts_with(['.', '/']) {
                specifier.to_owned()
            } else {
                format!("./{specifier}")
            }),
            range: byte_range(path.span),
            kind: ModuleEdgeKind::DynamicImport,
            require: false,
        })
    }

    fn typescript_require(import: &TSImportEqualsDeclaration<'_>) -> Option<Self> {
        let TSModuleReference::ExternalModuleReference(quoted) = &import.module_reference else {
            return None;
        };
        Some(Self {
            specifier: quoted.expression.value.as_str().map(str::to_owned),
            range: byte_range(quoted.expression.span),
            kind: static_kind(import.import_kind.is_type(), true),
            require: true,
        })
    }
}

/// Every request of a file, and whether the file binds the name `require` itself.
#[derive(Default)]
pub(super) struct ModuleRequests {
    pub(super) requests: Vec<Request>,
    pub(super) require_binding: bool,
}

impl<'a> Visit<'a> for ModuleRequests {
    fn enter_node(&mut self, node: AstKind<'a>) {
        let request = match node {
            AstKind::ImportExpression(import) => Some(Request::dynamic(import)),
            AstKind::CallExpression(call) => Request::required(call),
            AstKind::NewExpression(created) => Request::script_url(created),
            AstKind::TSImportEqualsDeclaration(import) => Request::typescript_require(import),
            AstKind::TSImportType(import) => Some(Request {
                specifier: import.source.value.as_str().map(str::to_owned),
                range: byte_range(import.source.span),
                kind: ModuleEdgeKind::TypeOnly,
                require: false,
            }),
            _ => None,
        };
        self.requests.extend(request);
    }

    fn visit_binding_identifier(&mut self, binding: &BindingIdentifier<'a>) {
        self.require_binding |= binding.name == "require";
        oxc::ast_visit::walk::walk_binding_identifier(self, binding);
    }
}

const fn static_kind(type_only: bool, is_import: bool) -> ModuleEdgeKind {
    match (type_only, is_import) {
        (true, _) => ModuleEdgeKind::TypeOnly,
        (false, true) => ModuleEdgeKind::Import,
        (false, false) => ModuleEdgeKind::ReExport,
    }
}

/// An Oxc offset is a `u32`; a value that does not fit `usize` never names a position, so it
/// stays out of range and fails the position lookup instead of selecting the wrong text.
fn byte_range(span: OxcSpan) -> Range<usize> {
    usize::try_from(span.start).unwrap_or(usize::MAX)..usize::try_from(span.end).unwrap_or(usize::MAX)
}
