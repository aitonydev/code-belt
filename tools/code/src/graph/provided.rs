//! The module edges that a Python, Java or Go file makes, as the owner of the language resolves
//! each import. Code Belt reads only where each import names what it imports. The language provider
//! resolves a Python module or a Java type to its file; Go's own `go list` resolves an import path
//! to the files of its package that the build compiles, so build constraints are honoured.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::ops::Range;
use std::path::Path;

use code_contract::{
    EvidenceSource, FileAnswer, FileOutcome, FileTarget, Gap, ModuleEdge, ModuleEdgeKind, Origin, Provider as Program, Refusal,
    WorkspacePath,
};
use serde::Deserialize;

use crate::provider::{Language, Provider};
use crate::question::Ending;
use crate::session::{self, NoAnswer};
use crate::workspace::{self, Occurrence};
use crate::{Code, syntax};

type Found = (Vec<ModuleEdge>, Vec<Gap>);

impl Code {
    /// The module edges of a Python, Java or Go file. A module outside the workspace, such as the
    /// standard library or an installed package, is a consumer outside it and makes no edge; an
    /// import that its owner cannot resolve is a gap.
    pub(super) fn provided_outgoing(
        &self,
        file: &WorkspacePath,
        language: Language,
        text: &str,
        stop: &dyn Fn() -> bool,
    ) -> Result<FileOutcome, Ending> {
        let not_read = |reason: String| Refusal::TargetFileNotRead { file: file.clone(), reason };
        let places = syntax::import_places(text, file).ok_or_else(|| not_read("the file could not be parsed".to_owned()))?;
        let mut imports = Vec::new();
        for place in places {
            let at = workspace::occurrence_at(text, place.start, place.end).map_err(not_read)?;
            imports.push((place, at));
        }
        let (mut edges, gaps) = match language {
            _ if imports.is_empty() => (Vec::new(), Vec::new()),
            Language::Go => go_listed(self.workspace(), file, text, &imports, stop)?,
            _ => self.defined(language, file, text, &imports, stop)?,
        };
        edges.sort_by(|left, right| (&left.from, &left.to).cmp(&(&right.from, &right.to)));
        edges.dedup();
        let mut read = BTreeMap::from([(file.clone(), blake3::hash(text.as_bytes()))]);
        for edge in &edges {
            let digest = workspace::text(self.workspace(), &edge.to).map(|target| blake3::hash(target.as_bytes()));
            read.insert(
                edge.to.clone(),
                digest.map_err(|reason| Refusal::TargetFileNotRead { file: edge.to.clone(), reason })?,
            );
        }
        let snapshot = super::snapshot(self.workspace(), &read)?;
        let population = u32::try_from(read.len()).unwrap_or(u32::MAX);
        let answer = FileAnswer {
            target: FileTarget::File { file: file.clone() },
            module_edges: edges,
            format_references: Vec::new(),
            framework_uses: Vec::new(),
            declaration_uses: Vec::new(),
            limits: super::limits(),
            snapshot,
        };
        Ok(ait_core::Outcome::settle(answer, population, gaps))
    }

    /// The edges of the imports that the language provider resolves to another file of the
    /// workspace, and the gaps of those it does not.
    fn defined(
        &self,
        language: Language,
        file: &WorkspacePath,
        text: &str,
        imports: &[(Range<usize>, Occurrence)],
        stop: &dyn Fn() -> bool,
    ) -> Result<Found, Ending> {
        self.ask_provider(language, stop, |provider| {
            resolved(provider, file, text, imports, stop)
        })
        .map(|(found, _)| found)
    }
}

fn resolved(
    provider: &mut Provider,
    file: &WorkspacePath,
    text: &str,
    imports: &[(Range<usize>, Occurrence)],
    stop: &dyn Fn() -> bool,
) -> Result<Found, Ending> {
    let origin = Origin { source: EvidenceSource::LanguageProvider, program: provider.info() };
    let mut edges = Vec::new();
    let mut gaps = Vec::new();
    for (_, at) in imports {
        let (definitions, unresolved) = provider.definitions_at(file, text, at, stop)?;
        gaps.extend(unresolved);
        let from = span(file, at)?;
        edges.extend(
            definitions
                .iter()
                .filter_map(crate::provider::definition_file)
                .filter(|to| *to != file && Path::new(to.as_str()).extension().is_some())
                .map(|to| ModuleEdge {
                    from: from.clone(),
                    to: to.clone(),
                    kind: ModuleEdgeKind::Import,
                    origin: origin.clone(),
                }),
        );
    }
    Ok((edges, gaps))
}

fn span(file: &WorkspacePath, at: &Occurrence) -> Result<code_contract::Span, Ending> {
    at.span(file)
        .map_err(|reason| Refusal::TargetFileNotRead { file: file.clone(), reason }.into())
}

/// One package as `go list -json` prints it.
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Listed {
    import_path: String,
    #[serde(default)]
    dir: Option<String>,
    #[serde(default)]
    go_files: Vec<String>,
    #[serde(default)]
    cgo_files: Vec<String>,
    #[serde(default)]
    error: Option<ListError>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct ListError {
    err: String,
}

/// The edges from each import of a Go file to every file of the imported package that the build
/// compiles, as `go list` reads them from the folder of the file, without the network. A package
/// that `go list` cannot load is a gap at each import of it.
fn go_listed(
    root: &Path,
    file: &WorkspacePath,
    text: &str,
    imports: &[(Range<usize>, Occurrence)],
    stop: &dyn Fn() -> bool,
) -> Result<Found, Ending> {
    let folder = root.join(file.as_str());
    let folder = folder.parent().unwrap_or(root);
    let go = session::behind_the_shim("go", folder);
    let origin = match go_origin(&go) {
        Ok(origin) => origin,
        Err(gap) => return Ok((Vec::new(), vec![gap])),
    };
    let paths: Vec<&str> = imports
        .iter()
        .filter_map(|(place, _)| text.get(place.clone()))
        .collect();
    let packages = match go_list(&go, folder, &paths, stop)? {
        Ok(packages) => packages,
        Err(reason) => {
            return Ok((
                Vec::new(),
                imports
                    .iter()
                    .map(|(_, at)| unresolved(file, at, reason.clone()))
                    .collect(),
            ));
        }
    };
    let mut edges = Vec::new();
    let mut gaps = Vec::new();
    for (place, at) in imports {
        let (files, gap) = package_files(
            root,
            packages.get(text.get(place.clone()).unwrap_or_default()),
        );
        gaps.extend(gap.map(|reason| unresolved(file, at, reason)));
        let from = span(file, at)?;
        edges.extend(files.into_iter().map(|to| ModuleEdge {
            from: from.clone(),
            to,
            kind: ModuleEdgeKind::Import,
            origin: origin.clone(),
        }));
    }
    Ok((edges, gaps))
}

/// The go command that lists packages, as an answer labels the edges it gave.
fn go_origin(go: &Path) -> Result<Origin, Gap> {
    let environment = std::env::vars_os().collect();
    let printed = super::process::run(
        go,
        vec!["version".into()],
        Path::new("/"),
        environment,
        &|| false,
    )
    .ok();
    let version = printed.and_then(|printed| session::version_token(&String::from_utf8(printed).ok()?));
    let version = version.ok_or_else(|| Gap::EvidenceSourceUnavailable {
        source: EvidenceSource::ModuleGraph,
        program: "go".to_owned(),
        install: "Install Go and put it on PATH.".to_owned(),
    })?;
    Ok(Origin { source: EvidenceSource::ModuleGraph, program: Program { name: "go".to_owned(), version } })
}

/// The files of the package that go list loaded for one import, and why it could not load it.
fn package_files(root: &Path, package: Option<&Listed>) -> (Vec<WorkspacePath>, Option<String>) {
    let Some(package) = package else {
        return (
            Vec::new(),
            Some("go list did not answer for this import path".to_owned()),
        );
    };
    let error = package
        .error
        .as_ref()
        .map(|error| format!("go list could not load the package: {}", error.err));
    (compiled(root, package), error)
}

/// The files of the package that the build compiles and that lie in the workspace.
fn compiled(root: &Path, package: &Listed) -> Vec<WorkspacePath> {
    let Some(dir) = package.dir.as_deref() else {
        return Vec::new();
    };
    let canonical = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    let Some(inside) = [root, canonical.as_path()]
        .into_iter()
        .find_map(|root| Path::new(dir).strip_prefix(root).ok())
    else {
        return Vec::new();
    };
    package
        .go_files
        .iter()
        .chain(&package.cgo_files)
        .filter_map(|name| WorkspacePath::parse(&inside.join(name).to_string_lossy()).ok())
        .collect()
}

fn unresolved(file: &WorkspacePath, at: &Occurrence, reason: String) -> Gap {
    crate::answer::no_verdict(file.clone(), vec![at.position], reason)
}

/// The packages of the import paths, by path, as `go list` loads them in `folder`, or why it
/// loaded none.
fn go_list(
    go: &Path,
    folder: &Path,
    paths: &[&str],
    stop: &dyn Fn() -> bool,
) -> Result<Result<BTreeMap<String, Listed>, String>, Ending> {
    if let Some(flag) = paths.iter().find(|path| path.starts_with('-')) {
        return Ok(Err(format!(
            "the import path {flag} reads as an option of go list"
        )));
    }
    let args = ["list", "-e", "-json=ImportPath,Dir,GoFiles,CgoFiles,Error"]
        .into_iter()
        .chain(paths.iter().copied())
        .map(OsString::from)
        .collect();
    let mut environment: BTreeMap<OsString, OsString> = std::env::vars_os().collect();
    environment.insert("GOPROXY".into(), "off".into());
    let output = match super::process::run(go, args, folder, environment, stop) {
        Ok(output) => output,
        Err(NoAnswer::Stopped) => return Err(Ending::Cancelled),
        Err(NoAnswer::Failed(_, detail)) => return Ok(Err(format!("go list failed: {}", detail.trim()))),
    };
    Ok(serde_json::Deserializer::from_slice(&output)
        .into_iter::<Listed>()
        .map(|package| package.map(|package| (package.import_path.clone(), package)))
        .collect::<Result<_, _>>()
        .map_err(|error| format!("go list printed what is not a package: {error}")))
}
