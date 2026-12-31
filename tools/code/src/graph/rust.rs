//! The module tree rooted at each Cargo target: the module edges of Rust files, from Cargo
//! metadata and the module declarations and use declarations of each file.

mod attributes;
mod cargo;
pub(super) mod compiled;
mod crates;
mod input;
mod kept;
mod launches;
pub(super) mod metadata;
mod modules;
pub(super) mod syntax;
mod tree;

use std::collections::{BTreeMap, BTreeSet, btree_map::Entry};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use code_contract::{EvidenceSource, FrameworkUse, Gap, Origin, Provider, WorkspacePath};
use rayon::prelude::*;

pub(crate) use attributes::read as attribute_coverage;
pub(crate) use cargo::provider as cargo_provider;

use self::input::Input;
use self::syntax::RustFile;
use super::Graph;
use crate::question::Ending;
use crate::shown::Text;
use crate::syntax::rust::edition;
use crate::workspace::{self, Occurrence, Sources};

fn syntax_origin() -> Origin {
    Origin {
        source: EvidenceSource::Syntax,
        program: Provider { name: "tree-sitter-rust".to_owned(), version: "0.24.2".to_owned() },
    }
}

/// Cargo builds a library, a binary or a build script from its root file by path, so no source
/// names that file. Tests, examples and benches stay with the reference evidence.
pub(crate) fn cargo_root_use(
    root: &Path,
    file: &WorkspacePath,
    stop: &dyn Fn() -> bool,
) -> Result<(Option<FrameworkUse>, Vec<Gap>), Ending> {
    if crate::provider::Language::of(Path::new(file.as_str())) != Some(crate::provider::Language::Rust) {
        return Ok((None, Vec::new()));
    }
    let (origin, projects) = cargo::projects_with_origin(root, std::iter::once(file), stop)?;
    let origin = match origin {
        Ok(origin) => origin,
        Err(gap) => return Ok((None, vec![gap])),
    };
    let built = projects
        .packages
        .iter()
        .flat_map(|package| &package.targets)
        .filter(|target| {
            target.library()
                || target
                    .kind
                    .iter()
                    .any(|kind| kind == "bin" || kind == "custom-build")
        })
        .any(|target| cargo::relative(root, &target.src_path).as_ref() == Some(file));
    let found = built.then(|| FrameworkUse { framework: "cargo".to_owned(), file: file.clone(), origin });
    Ok((found, projects.gaps))
}

pub(super) fn module_declarations(sources: &Sources) -> Vec<(&WorkspacePath, Occurrence)> {
    sources
        .iter()
        .filter(|(_, (language, _))| *language == crate::provider::Language::Rust)
        .filter_map(|(file, (_, text))| Some((file, text, RustFile::of(text)?)))
        .flat_map(|(file, text, syntax)| {
            let modules = syntax.scopes.iter().flat_map(|scope| &scope.modules);
            modules
                .filter_map(|module| workspace::occurrence_at(text, module.range.start, module.range.end).ok())
                .map(|at| (file, at))
                .collect::<Vec<_>>()
        })
        .collect()
}

pub(super) fn generated_input_gaps<'a>(sources: &Sources, files: impl Iterator<Item = &'a WorkspacePath>) -> Vec<Gap> {
    files
        .filter_map(|file| {
            let (language, text) = sources.get(file)?;
            (*language == crate::provider::Language::Rust).then_some(())?;
            let includes = RustFile::of(text)?.includes.clone();
            let at: Vec<_> = includes
                .into_iter()
                .filter_map(|range| workspace::occurrence_at(text, range.start, range.start).ok())
                .map(|occurrence| occurrence.position)
                .collect();
            (!at.is_empty()).then(|| {
                crate::answer::no_verdict(
                    file.clone(),
                    at,
                    "the selected Rust source uses include! and has no current generated-input receipt".to_owned(),
                )
            })
        })
        .collect()
}

pub(crate) fn admitted_inputs(
    root: &Path,
    file: &WorkspacePath,
    stop: &dyn Fn() -> bool,
) -> Result<workspace::Digests, Ending> {
    let cannot_admit = |reason: String| crate::change::malformed(&reason);
    let (origin, mut projects) = cargo::projects_with_origin(root, std::iter::once(file), stop)?;
    let origin = origin.map_err(|gap| cannot_admit(gap.to_string()))?;
    let targets = cargo::inventory(root, &projects.packages, &origin, &mut projects.gaps);
    if let Some(gap) = projects.gaps.first() {
        return Err(cannot_admit(gap.to_string()).into());
    }
    if targets.is_empty() {
        return Err(cannot_admit(format!("Cargo did not admit a target inventory for {file}")).into());
    }
    for path in targets.keys().map(|target| &target.root) {
        let Entry::Vacant(entry) = projects.read.entry(path.clone()) else {
            continue;
        };
        let text =
            workspace::text(root, path).map_err(|error| cannot_admit(format!("the Cargo target source {path}: {error}")))?;
        entry.insert(blake3::hash(text.as_bytes()));
    }
    Ok(projects.read)
}

pub(super) enum Evidence<'a> {
    Modules,
    Inventory,
    Bindings(Bindings<'a>),
}

impl Evidence<'static> {
    pub(super) fn for_reach(request: &code_contract::Reach) -> Self {
        use crate::provider::Language;
        use code_contract::{ChangeSet, ReachDepth};

        match (&request.change, request.depth) {
            (ChangeSet::Symbol { file, .. }, ReachDepth::Direct)
                if Language::of(Path::new(file.as_str())) == Some(Language::Rust) =>
            {
                Self::Inventory
            }
            _ => Self::Modules,
        }
    }
}

pub(super) struct Bindings<'a> {
    provider: &'a mut crate::provider::Provider,
    candidates: BTreeSet<WorkspacePath>,
}

/// The seed owns semantic coverage while the Rust provider is leased, including
/// in kept mode. The outer direct walk independently checks the Cargo inventory.
pub(crate) fn binding_gaps(
    root: &Path,
    provider: &mut crate::provider::Provider,
    record: &crate::provider::Record,
    stop: &dyn Fn() -> bool,
) -> Result<Vec<Gap>, Ending> {
    if !provider.uses_cargo() || provider.not_ready().is_some() {
        return Ok(Vec::new());
    }
    let (files, gaps) = workspace::texts_of(root, None, |path| {
        crate::provider::Language::of(path) == Some(crate::provider::Language::Rust)
    })?;
    let mut graph = Graph { gaps, ..Graph::default() };
    // Every possible caller and implementation must have its test role settled.
    let candidates = record
        .examined
        .iter()
        .filter(|(_, sites)| sites.iter().any(crate::answer::Examined::may_refer))
        .map(|(file, _)| file)
        .chain(record.implementations.iter().map(|item| item.span.file()))
        .cloned()
        .collect();
    edges(
        root,
        files.iter().map(|(file, text)| (file, text.as_str())),
        stop,
        &mut graph,
        Evidence::Bindings(Bindings { provider, candidates }),
    )?;
    Ok(graph.gaps)
}

pub(super) fn edges<'a>(
    root: &Path,
    sources: impl Iterator<Item = (&'a WorkspacePath, &'a str)> + Clone,
    stop: &dyn Fn() -> bool,
    graph: &mut Graph,
    evidence: Evidence<'_>,
) -> Result<(), Ending> {
    let Some((origin, packages)) = target_inventory(root, sources.clone().map(|(file, _)| file), graph, stop)? else {
        return Ok(());
    };
    let parsed = parse(sources, graph, stop)?;
    let bindings = match evidence {
        Evidence::Inventory => return Ok(()),
        Evidence::Modules => None,
        Evidence::Bindings(bindings) => Some(bindings),
    };
    let mut input = Input { root, origin, parsed, seen: BTreeSet::new(), graph, stop, bindings };
    input.resolve(&packages)
}

fn target_inventory<'a>(
    root: &Path,
    files: impl Iterator<Item = &'a WorkspacePath> + Clone,
    graph: &mut Graph,
    stop: &dyn Fn() -> bool,
) -> Result<Option<(Origin, Vec<cargo::Package>)>, Ending> {
    if files.clone().next().is_none() {
        return Ok(None);
    }
    let (origin, mut projects) = cargo::projects_with_origin(root, files, stop)?;
    let origin = match origin {
        Ok(origin) => origin,
        Err(gap) => {
            graph.gaps.push(gap);
            return Ok(None);
        }
    };
    graph.rust_targets = cargo::inventory(root, &projects.packages, &origin, &mut projects.gaps);
    for target in graph.rust_targets.keys() {
        graph.roots.insert(target.root.clone());
        graph
            .tests
            .extend(target.is("test").then(|| target.root.clone()));
    }
    graph.may_compile_unseen |= !projects.gaps.is_empty();
    graph.gaps.extend(projects.gaps);
    graph.read.extend(projects.read);
    Ok(Some((origin, projects.packages)))
}

type Parsed<'a> = BTreeMap<&'a WorkspacePath, (Arc<RustFile>, Text<'a>)>;

fn parse<'a>(
    files: impl Iterator<Item = (&'a WorkspacePath, &'a str)>,
    graph: &mut Graph,
    stop: &dyn Fn() -> bool,
) -> Result<Parsed<'a>, Ending> {
    let files: Vec<_> = files.collect();
    let read: Vec<_> = files
        .par_iter()
        .map(|(file, text)| Some((RustFile::of(text)?, Text::new(file, text))))
        .collect();
    Ending::check_stop(stop)?;
    let mut parsed = BTreeMap::new();
    for ((file, text), read) in files.into_iter().zip(read) {
        let Some((syntax, lines)) = read else {
            let editions = graph
                .rust_targets
                .keys()
                .filter(|target| &target.root == file)
                .map(|target| target.edition.as_str());
            let gap = edition::accepted_target(text, editions).map_or_else(
                || Gap::UnparsedFile {
                    file: file.clone(),
                    origin: syntax_origin(),
                },
                |edition| crate::answer::no_verdict(file.clone(), Vec::new(), format!("ra_ap_syntax parsed this target in Cargo edition {edition}. The tree-sitter module reader could not read its dependencies.")),
            );
            graph.gaps.push(gap);
            continue;
        };
        graph.tests.extend(syntax.has_tests.then(|| file.clone()));
        graph.may_compile_unseen |= !syntax.includes.is_empty();
        parsed.insert(file, (syntax, lines));
    }
    Ok(parsed)
}

pub(super) type Names = Vec<String>;

pub(super) struct Instance {
    pub(super) file: WorkspacePath,
    logical: Names,
    directory: PathBuf,
    ancestors: Vec<WorkspacePath>,
}
