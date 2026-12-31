//! Import meanings in builds that tsrs does not load through the default projects.

use std::cell::OnceCell;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use code_contract::{Gap, Refusal, WorkspacePath};
use oxc_resolver::{CompilerOptions, TsConfig, TsconfigDiscovery, TsconfigOptions, TsconfigReferences};

use super::{AdmittedFiles, Graph, ModuleRequests, Resolver};
use crate::Ending;
use crate::provider::Language;
use crate::workspace::{Digests, View};

#[derive(Default)]
pub(crate) struct AlternateImports {
    pub(crate) different: BTreeMap<WorkspacePath, String>,
    pub(crate) read: Digests,
}

impl AlternateImports {
    pub(crate) fn read<'a>(
        view: &View,
        language: Language,
        files: impl Iterator<Item = (&'a WorkspacePath, &'a str)>,
        stop: &dyn Fn() -> bool,
    ) -> Result<Self, Ending> {
        if language != Language::TypeScript {
            return Ok(Self::default());
        }
        let inventory = view.files(None, stop)?;
        let paths = inventory
            .entries
            .iter()
            .flatten()
            .map(ignore::DirEntry::path);
        let mut seen = BTreeSet::new();
        let mut files = files
            .filter(|(file, _)| seen.insert(*file))
            .map(|(file, text)| Source { file, text, imports: OnceCell::new() })
            .skip_while(|source| !source.has_import())
            .peekable();
        let Some(projects) = Projects::discover(view.root(), paths, || files.peek().is_some())? else {
            return Ok(Self::default());
        };
        let mut result = Self::default();
        for source in files {
            Ending::check_stop(stop)?;
            if let Some(reason) = projects.difference(&source)? {
                result.different.insert(source.file.clone(), reason);
            }
        }
        result.read = projects.read_inputs()?;
        Ok(result)
    }

    pub(crate) fn gaps(&self) -> impl Iterator<Item = Gap> {
        self.different.keys().filter_map(|file| self.gap(file))
    }

    pub(crate) fn gap(&self, file: &WorkspacePath) -> Option<Gap> {
        self.different
            .get(file)
            .map(|reason| crate::answer::no_verdict(file.clone(), Vec::new(), reason.clone()))
    }
}

struct Source<'a> {
    file: &'a WorkspacePath,
    text: &'a str,
    imports: OnceCell<Option<ModuleRequests>>,
}

impl Source<'_> {
    fn requests(&self) -> Option<&ModuleRequests> {
        self.imports
            .get_or_init(|| ModuleRequests::of(self.file, self.text))
            .as_ref()
    }

    fn has_import(&self) -> bool {
        self.requests().is_some_and(|sites| {
            sites
                .requests
                .iter()
                .any(|site| site.name(sites.require_binding).is_some())
        })
    }
}

struct Projects {
    normal: Resolver,
    defaults: Vec<PathBuf>,
    /// Every config that a default project leads to. Reading them all costs more than the rest of a
    /// short question, so they are read only once an import resolves differently.
    loaded: OnceCell<BTreeSet<PathBuf>>,
    other: Vec<(WorkspacePath, Resolver)>,
    solution: WorkspacePath,
}

fn config(path: &Path) -> Option<(&Path, &str)> {
    let name = path.file_name()?.to_str()?;
    let suffix = name
        .strip_prefix("tsconfig.")
        .or_else(|| name.strip_prefix("jsconfig."))?;
    path.extension()?
        .eq_ignore_ascii_case("json")
        .then_some((path, suffix))
}

impl Projects {
    fn discover<'a>(
        root: &Path,
        paths: impl Iterator<Item = &'a Path>,
        has_import: impl FnOnce() -> bool,
    ) -> Result<Option<Self>, Refusal> {
        let (defaults, other): (Vec<_>, Vec<_>) = paths
            .filter_map(config)
            .partition(|(_, suffix)| *suffix == "json");
        if other.is_empty() || !has_import() {
            return Ok(None);
        }
        let solution = WorkspacePath::parse(".code-belt-solution.json")
            .map_err(|error| Refusal::WorkspaceNotRead { reason: error.to_string() })?;
        let mut projects = Self {
            normal: Resolver::new(root),
            defaults: defaults
                .into_iter()
                .map(|(path, _)| path.to_path_buf())
                .collect(),
            loaded: OnceCell::new(),
            other: Vec::new(),
            solution,
        };
        for (path, _) in other {
            projects.add(path)?;
        }
        Ok((!projects.other.is_empty()).then_some(projects))
    }

    /// Whether tsrs loads this config through a default project.
    fn is_loaded(&self, config: &WorkspacePath) -> bool {
        self.loaded
            .get_or_init(|| {
                let mut seen = BTreeSet::new();
                for path in &self.defaults {
                    if let Ok(config) = self.normal.imports.resolve_tsconfig(path) {
                        reachable(&config, &mut seen);
                    }
                }
                seen
            })
            .contains(&self.normal.files.root().join(config.as_str()))
    }

    fn add(&mut self, path: &Path) -> Result<(), Refusal> {
        let root = self.normal.files.root();
        let name = path
            .strip_prefix(root)
            .ok()
            .and_then(crate::workspace::reported_path)
            .ok_or_else(|| Refusal::WorkspaceNotRead {
                reason: "a TypeScript project name is not a workspace path".to_owned(),
            })?;
        let config = self
            .normal
            .imports
            .resolve_tsconfig(path)
            .map_err(|_| Refusal::WorkspaceNotRead { reason: format!("cannot read TypeScript configuration {name}") })?;
        if same_resolution(&config.compiler_options, &CompilerOptions::default()) {
            return Ok(());
        }
        // A manually selected config alone is applied even to excluded files.
        // Make it a reference of an empty in-memory solution so Oxc applies
        // its own files/include/exclude and inherited directory rules.
        let solution = serde_json::json!({"files":[],"references":[{"path":name.as_str()}]});
        let overlay = BTreeMap::from([(
            self.solution.clone(),
            Some(solution.to_string().into_bytes()),
        )]);
        let files = AdmittedFiles::before(root, Arc::new(overlay));
        let discovery = TsconfigDiscovery::Manual(TsconfigOptions {
            config_file: root.join(self.solution.as_str()),
            references: TsconfigReferences::Auto,
        });
        self.other
            .push((name, Resolver::configured(files, &discovery)));
        Ok(())
    }

    fn difference(&self, source: &Source<'_>) -> Result<Option<String>, Refusal> {
        let file = source.file;
        let path = self.normal.files.root().join(file.as_str());
        let default = self
            .normal
            .imports
            .find_tsconfig(&path)
            .map_err(|_| Refusal::WorkspaceNotRead {
                reason: format!("cannot determine the default TypeScript project for {file}"),
            })?;
        for (config, other) in &self.other {
            if !other.applies(config, &path, default.as_deref())? {
                continue;
            }
            if let Some(specifier) = source
                .requests()
                .and_then(|sites| sites.changed(file, &self.normal, other))
                && !self.is_loaded(config)
            {
                let name = ait_core::redact::redact(specifier);
                return Ok(Some(format!(
                    "{config} resolves import {:?} differently from the default project",
                    name.text()
                )));
            }
        }
        Ok(None)
    }

    fn read_inputs(self) -> Result<Digests, Refusal> {
        let mut graph = Graph::default();
        self.normal.finish(&mut graph);
        for (_, resolver) in self.other {
            resolver.finish(&mut graph);
        }
        graph.read.remove(&self.solution);
        if let Some(gap) = graph.gaps.first() {
            return Err(Refusal::WorkspaceNotRead { reason: gap.to_string() });
        }
        Ok(graph.read)
    }
}

fn reachable(config: &TsConfig, seen: &mut BTreeSet<PathBuf>) {
    if seen.insert(config.path().to_path_buf()) {
        for child in &config.references_resolved {
            reachable(child, seen);
        }
    }
}

impl Resolver {
    fn applies(&self, config: &WorkspacePath, path: &Path, default: Option<&TsConfig>) -> Result<bool, Refusal> {
        let owner = self
            .imports
            .find_tsconfig(path)
            .map_err(|_| Refusal::WorkspaceNotRead { reason: format!("cannot determine the files included by {config}") })?;
        Ok(owner.is_some_and(|owner| {
            owner.path() == self.files.root().join(config.as_str())
                && default.is_none_or(|default| !same_resolution(&owner.compiler_options, &default.compiler_options))
        }))
    }
}

// Oxc has already resolved extends and made inherited paths absolute.
fn same_resolution(a: &CompilerOptions, b: &CompilerOptions) -> bool {
    a.paths == b.paths
        && a.base_url == b.base_url
        && a.module_suffixes == b.module_suffixes
        && a.root_dirs == b.root_dirs
        && a.custom_conditions == b.custom_conditions
}

impl ModuleRequests {
    fn changed(&self, file: &WorkspacePath, normal: &Resolver, other: &Resolver) -> Option<&str> {
        self.requests.iter().find_map(|request| {
            let specifier = request.name(self.require_binding)?;
            let resolve = |project: &Resolver| project.resolve(file, request, self.require_binding);
            (resolve(normal) != resolve(other)).then_some(specifier)
        })
    }
}
