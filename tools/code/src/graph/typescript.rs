//! TypeScript and JavaScript module requests: Oxc reads the statements, and Oxc's resolver maps
//! each specifier to a file that the workspace admits.

mod files;
mod projects;
mod requests;
mod test_entry;
#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use code_contract::{EvidenceSource, Gap, ModuleEdge, Origin, Provider, WorkspacePath};
use oxc::allocator::Allocator;
use oxc::ast_visit::Visit;
use oxc_resolver::{ResolveError, ResolveOptions, ResolverGeneric, TsconfigDiscovery};

use self::files::AdmittedFiles;
pub(super) use self::files::BeforeFiles;
pub(crate) use self::projects::AlternateImports;
use self::requests::{ModuleRequests, Request};
use super::Graph;
use super::span::span;
use crate::question::Ending;
use crate::shown::Text;

/// The specifier of a request whose module name the file computes when it runs.
pub(crate) const COMPUTED: &str = "<computed module name>";

const BUN_BUILTINS: [&str; 5] = ["bun", "bun:ffi", "bun:jsc", "bun:sqlite", "bun:test"];

pub(crate) fn origin() -> Origin {
    Origin {
        source: EvidenceSource::ModuleGraph,
        program: Provider { name: "oxc_resolver".to_owned(), version: "11.25.1".to_owned() },
    }
}

pub(super) struct Resolver {
    files: AdmittedFiles,
    imports: ResolverGeneric<AdmittedFiles>,
    requires: ResolverGeneric<AdmittedFiles>,
    types: ResolverGeneric<AdmittedFiles>,
}

impl Resolver {
    pub(super) fn new(root: &Path) -> Self {
        Self::configured(AdmittedFiles::at(root), &TsconfigDiscovery::Auto)
    }

    pub(super) fn before(root: &Path, files: Arc<BeforeFiles>) -> Self {
        Self::configured(AdmittedFiles::before(root, files), &TsconfigDiscovery::Auto)
    }

    fn configured(files: AdmittedFiles, discovery: &TsconfigDiscovery) -> Self {
        let options = |condition| ResolveOptions { tsconfig: Some(discovery.clone()), ..options(condition) };
        let imports = ResolverGeneric::new_with_file_system(files.clone(), options("import"));
        let requires = imports.clone_with_options(options("require"));
        let mut type_options = options("import");
        type_options.condition_names.insert(0, "types".to_owned());
        let types = imports.clone_with_options(type_options);
        Self { files, imports, requires, types }
    }

    pub(super) fn edges(&self, file: &WorkspacePath, text: &str, graph: &mut Graph) -> Result<(), Ending> {
        let source_type = crate::syntax::source_type(file);
        let allocator = Allocator::default();
        let Some(parsed) = crate::syntax::module(&allocator, text, source_type).filter(|parsed| parsed.clean) else {
            graph
                .gaps
                .push(Gap::UnparsedFile { file: file.clone(), origin: crate::syntax::origin() });
            return Ok(());
        };
        graph.typescript_entry(file, &parsed);
        let text = Text::new(file, text);
        let requests = ModuleRequests::read(&parsed);
        for request in &requests.requests {
            self.edge(&text, request, requests.require_binding, graph)?;
        }
        Ok(())
    }

    fn edge(&self, text: &Text<'_>, request: &Request, require_binding: bool, graph: &mut Graph) -> Result<(), Ending> {
        let from = span(text, request.range())?;
        let name = request.specifier().unwrap_or(COMPUTED);
        let resolved = self
            .resolve(text.file, request, require_binding)
            .and_then(|path| path.map_or(Ok(None), |path| self.files.module_path(&path)));
        match resolved {
            Ok(Some(to)) => graph
                .edges
                .push(ModuleEdge { from, to, kind: request.kind(), origin: origin() }),
            Ok(None) => {}
            Err(()) => graph.gaps.push(Gap::UnresolvedImport {
                file: text.file.clone(),
                at: vec![from.start()],
                specifier: ait_core::redact::redact(name).text().to_owned(),
            }),
        }
        Ok(())
    }

    fn resolve(&self, file: &WorkspacePath, request: &Request, require_binding: bool) -> Result<Option<PathBuf>, ()> {
        let specifier = request.name(require_binding).ok_or(())?;
        if BUN_BUILTINS.contains(&specifier) {
            return Ok(None);
        }
        let resolver = match (request.kind(), request.is_require()) {
            (code_contract::ModuleEdgeKind::TypeOnly, _) => &self.types,
            (_, true) => &self.requires,
            _ => &self.imports,
        };
        let path = self.files.root().join(file.as_str());
        match resolver.resolve_file(path, specifier) {
            Ok(found) => Ok(Some(found.into_path_buf())),
            Err(ResolveError::Builtin { .. }) => Ok(None),
            Err(_) => Err(()),
        }
    }

    pub(super) fn finish(self, graph: &mut Graph) {
        self.files.finish(graph);
    }
}

impl Graph {
    fn typescript_entry(&mut self, file: &WorkspacePath, parsed: &crate::syntax::Module<'_>) {
        if parsed.program.source_type.is_typescript_definition() && !parsed.record.has_module_syntax {
            self.roots.insert(file.clone());
        }
        match test_entry::registered(&parsed.program) {
            Some(true) => {
                self.tests.insert(file.clone());
            }
            Some(false) => {}
            None => self
                .gaps
                .push(Gap::UnparsedFile { file: file.clone(), origin: crate::syntax::origin() }),
        }
    }
}

impl ModuleRequests {
    fn of(file: &WorkspacePath, text: &str) -> Option<Self> {
        let allocator = Allocator::default();
        let module = crate::syntax::module(&allocator, text, crate::syntax::source_type(file))?;
        Some(Self::read(&module))
    }

    fn read(parsed: &crate::syntax::Module<'_>) -> Self {
        let mut requests = Self::default();
        for (source, sites) in &parsed.record.requested_modules {
            requests
                .requests
                .extend(sites.iter().map(|site| Request::statement(source, site)));
        }
        requests.visit_program(&parsed.program);
        requests
    }
}

fn options(condition: &str) -> ResolveOptions {
    ResolveOptions {
        extensions: [
            ".ts", ".tsx", ".d.ts", ".mts", ".cts", ".js", ".jsx", ".mjs", ".cjs", ".json", ".node",
        ]
        .map(str::to_owned)
        .into(),
        extension_alias: [
            (".js", &[".ts", ".tsx", ".js"][..]),
            (".mjs", &[".mts", ".mjs"]),
            (".cjs", &[".cts", ".cjs"]),
        ]
        .map(|(extension, aliases)| {
            (
                extension.to_owned(),
                aliases.iter().map(|alias| (*alias).to_owned()).collect(),
            )
        })
        .into(),
        condition_names: [condition, "node", "default"].map(str::to_owned).into(),
        main_fields: ["module", "main"].map(str::to_owned).into(),
        builtin_modules: true,
        node_path: false,
        ..ResolveOptions::default()
    }
}
