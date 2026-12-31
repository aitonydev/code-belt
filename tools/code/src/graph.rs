//! The module edges of the admitted source files: which file imports, re-exports or dynamically
//! imports which other file. TypeScript and JavaScript edges come from Oxc and its resolver,
//! Rust edges from Cargo's metadata and the syntax of each module file. A file that a language
//! cannot resolve is a named gap, never a silently missing edge.

mod adjacency;
mod coupling;
mod naming;
mod packages;
mod probe;
pub(crate) mod process;
mod provided;
mod reach;
mod rust;
mod span;
mod test_paths;

pub(crate) use naming::Naming;
pub(crate) use packages::{by_name_origin, go_module_path};
pub(crate) use test_paths::TestPaths;
mod typescript;
pub(crate) use rust::admitted_inputs as rust_inputs;
pub(crate) use rust::attribute_coverage as rust_attribute_coverage;
pub(crate) use rust::binding_gaps as rust_binding_gaps;
pub(crate) use rust::compiled::{Compiled, compiled as cargo_compiled, own_workspace as own_cargo_workspace};
pub(crate) use rust::{cargo_provider, cargo_root_use};
pub(crate) use typescript::AlternateImports;
pub(crate) use typescript::{COMPUTED, origin as typescript_origin};

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use ait_core::Outcome;
use code_contract::{
    FileAnswer, FileOutcome, FileTarget, Gap, Limit, ModuleEdge, Origin, Refs, Refusal, Selector, Uses, WorkspacePath,
};
use rayon::prelude::*;

use crate::Code;
use crate::answer::closure;
use crate::provider::Language;
use crate::question::{Ending, settled};
use crate::workspace::{self, Sources};

/// The edges and gaps of one read of the source files, with the versions the answer rests on.
#[derive(Default)]
struct Graph {
    edges: Vec<ModuleEdge>,
    gaps: Vec<Gap>,
    read: BTreeMap<WorkspacePath, blake3::Hash>,
    tests: BTreeSet<WorkspacePath>,
    roots: BTreeSet<WorkspacePath>,
    rust_targets: BTreeMap<closure::Target, Origin>,
    /// Code Belt may be compiled from a file that the module walk does not read: a manifest that Cargo
    /// could not read, or an `include!`. A file that no walk reached is then not known to be unused.
    may_compile_unseen: bool,
}

/// How many files are parsed between two looks at whether the caller stopped the question.
const FILES_AT_ONCE: usize = 256;

#[derive(Clone, Copy)]
enum Direction {
    Incoming,
    Outgoing,
}

impl Graph {
    fn read(root: &Path, sources: &Sources, gaps: Vec<Gap>, stop: &dyn Fn() -> bool) -> Result<Self, Ending> {
        Self::read_for(root, sources, gaps, stop, rust::Evidence::Modules)
    }

    fn read_for(
        root: &Path,
        sources: &Sources,
        gaps: Vec<Gap>,
        stop: &dyn Fn() -> bool,
        evidence: rust::Evidence<'_>,
    ) -> Result<Self, Ending> {
        let mut graph = Self::read_typescript(typescript::Resolver::new(root), sources, gaps, stop)?;
        let rust = sources
            .iter()
            .filter_map(|(file, (language, text))| (*language == Language::Rust).then_some((file, text.as_str())));
        rust::edges(root, rust, stop, &mut graph, evidence)?;
        // No module reader reads the imports of another language, so its files stay open.
        graph
            .gaps
            .extend(sources.iter().filter_map(|(file, (language, _))| {
                let named = crate::syntax::language::of(Path::new(file.as_str()))?;
                (![Language::TypeScript, Language::Rust].contains(language))
                    .then(|| Gap::UnreadLanguage { file: file.clone(), language: named.name().to_owned() })
            }));
        graph.order_edges();
        Ok(graph)
    }

    fn read_typescript(
        resolver: typescript::Resolver,
        sources: &Sources,
        gaps: Vec<Gap>,
        stop: &dyn Fn() -> bool,
    ) -> Result<Self, Ending> {
        let mut graph = Self {
            gaps,
            read: sources
                .par_iter()
                .map(|(file, (_, text))| (file.clone(), blake3::hash(text.as_bytes())))
                .collect(),
            ..Self::default()
        };
        let files: Vec<_> = sources
            .iter()
            .filter(|(_, (language, _))| *language == Language::TypeScript)
            .collect();
        for files in files.chunks(FILES_AT_ONCE) {
            Ending::check_stop(stop)?;
            let read: Vec<Result<Self, Ending>> = files
                .par_iter()
                .map(|(file, (_, text))| {
                    let mut one = Self::default();
                    resolver.edges(file, text, &mut one).map(|()| one)
                })
                .collect();
            for one in read {
                graph.add(one?);
            }
        }
        resolver.finish(&mut graph);
        Ok(graph)
    }

    /// Adds what one file was read to hold.
    fn add(&mut self, file: Self) {
        self.edges.extend(file.edges);
        self.gaps.extend(file.gaps);
        self.tests.extend(file.tests);
        self.roots.extend(file.roots);
    }

    fn order_edges(&mut self) {
        self.edges.sort_by(|left, right| left.from.cmp(&right.from));
        self.edges.dedup();
    }

    fn snapshot(&self, root: &Path) -> Result<String, Ending> {
        snapshot(root, &self.read)
    }

    fn file_answer(mut self, root: &Path, file: &WorkspacePath, direction: Direction) -> Result<FileOutcome, Ending> {
        let snapshot = self.snapshot(root)?;
        self.edges.retain(|edge| match direction {
            Direction::Incoming => edge.to == *file,
            Direction::Outgoing => edge.from.file() == file,
        });
        let population = u32::try_from(self.read.len()).unwrap_or(u32::MAX);
        Ok(Outcome::settle(
            FileAnswer {
                target: FileTarget::File { file: file.clone() },
                module_edges: self.edges,
                format_references: Vec::new(),
                framework_uses: Vec::new(),
                declaration_uses: Vec::new(),
                limits: limits(),
                snapshot,
            },
            population,
            self.gaps,
        ))
    }
}

impl Code {
    /// The module edges that point at a source file, when the selector names one.
    pub(crate) fn module_refs(&self, request: &Refs, stop: impl Fn() -> bool) -> Option<FileOutcome> {
        let file = source_file(&request.target)?;
        Some(settled(self.file_edges(file, Direction::Incoming, &stop)))
    }

    /// The module edges that a source file makes, when the selector names one.
    pub(crate) fn module_uses(&self, request: &Uses, stop: impl Fn() -> bool) -> Option<FileOutcome> {
        let file = source_file(&request.target)?;
        Some(settled(self.file_edges(file, Direction::Outgoing, &stop)))
    }

    fn file_edges(&self, file: &WorkspacePath, direction: Direction, stop: &dyn Fn() -> bool) -> Result<FileOutcome, Ending> {
        let root = self.workspace();
        let file = physical_file(root, file).map_err(|reason| Refusal::TargetFileNotRead { file: file.clone(), reason })?;
        let target = source(root, &file)?;
        if matches!(direction, Direction::Outgoing) && matches!(target.0, Language::Python | Language::Go | Language::Java) {
            return self.provided_outgoing(&file, target.0, &target.1, stop);
        }
        let (mut candidates, gaps) = match (direction, target.0) {
            (Direction::Outgoing, Language::TypeScript) => (Sources::new(), Vec::new()),
            _ => workspace::sources(root, None)?,
        };
        candidates.retain(|_, (language, _)| *language == target.0);
        candidates.insert(file.clone(), target);
        Graph::read(root, &candidates, gaps, stop)?.file_answer(root, &file, direction)
    }
}

/// The module edges of the given source files, with the gaps and the digests the answer rests on.
/// Callers pass every source of the workspace: a Rust module tree and the files that import a file
/// are read from the files they are given, so a subset gives partial edges.
pub(crate) struct ModuleEdgesRead {
    pub(crate) edges: Vec<ModuleEdge>,
    pub(crate) gaps: Vec<Gap>,
    pub(crate) read: BTreeMap<WorkspacePath, blake3::Hash>,
    pub(crate) tests: BTreeSet<WorkspacePath>,
    pub(crate) roots: BTreeSet<WorkspacePath>,
    rust_targets: BTreeMap<closure::Target, Origin>,
    may_compile_unseen: bool,
}

pub(crate) fn module_edges(
    root: &Path,
    sources: &Sources,
    gaps: Vec<Gap>,
    stop: &dyn Fn() -> bool,
) -> Result<ModuleEdgesRead, Ending> {
    Graph::read(root, sources, gaps, stop).map(ModuleEdgesRead::from)
}

/// Resolves a bounded, admitted TypeScript inventory against a hypothetical file set.
/// The file set is visible only to this resolver. It makes no workspace changes.
#[cfg(unix)]
pub(crate) fn typescript_module_edges_for_hypothetical_files(
    root: &Path,
    sources: &Sources,
    files: BTreeMap<WorkspacePath, Option<Vec<u8>>>,
    stop: &dyn Fn() -> bool,
) -> Result<ModuleEdgesRead, Ending> {
    let resolver = typescript::Resolver::before(root, std::sync::Arc::new(files));
    let mut graph = Graph::read_typescript(resolver, sources, Vec::new(), stop)?;
    graph.order_edges();
    Ok(ModuleEdgesRead::from(graph))
}

impl From<Graph> for ModuleEdgesRead {
    fn from(graph: Graph) -> Self {
        Self {
            edges: graph.edges,
            gaps: graph.gaps,
            read: graph.read,
            tests: graph.tests,
            roots: graph.roots,
            rust_targets: graph.rust_targets,
            may_compile_unseen: graph.may_compile_unseen,
        }
    }
}

/// Refuses the answer when a file that it read has changed since the read.
fn snapshot(root: &Path, read: &BTreeMap<WorkspacePath, blake3::Hash>) -> Result<String, Ending> {
    let changed = read
        .par_iter()
        .find_first(|(file, before)| current_version(root, file).as_ref() != Some(*before));
    match changed {
        Some((file, _)) => Err(Refusal::SnapshotChanged { file: file.clone() }.into()),
        None => Ok(workspace::snapshot_name(read)),
    }
}

/// The workspace file that a selector names, when it is a source file that has module edges.
fn source_file(selector: &Selector) -> Option<&WorkspacePath> {
    let Selector::File { file } = selector else {
        return None;
    };
    Language::of(Path::new(file.as_str())).map(|_| file)
}

/// The file the path reaches once every link is followed, inside the admitted workspace.
pub(crate) fn physical_file(root: &Path, file: &WorkspacePath) -> Result<WorkspacePath, String> {
    let canonical = root
        .join(file.as_str())
        .canonicalize()
        .map_err(|error| error.to_string())?;
    let relative = canonical
        .strip_prefix(root)
        .map_err(|_| "the symbolic link leads outside the workspace".to_owned())?;
    let name = relative.to_str().ok_or("the file path is not UTF-8")?;
    WorkspacePath::parse(name).map_err(|error| error.to_string())
}

/// The digest of the file as it is now, or `None` when it cannot be read.
fn current_version(root: &Path, file: &WorkspacePath) -> Option<blake3::Hash> {
    let physical = physical_file(root, file).ok()?;
    workspace::digest_of(&root.join(physical.as_str()))
}

fn source(root: &Path, file: &WorkspacePath) -> Result<(Language, String), Ending> {
    let language = workspace::source_language(file)?;
    let text = workspace::target_text(root, file)?;
    Ok((language, text))
}

/// The limits that every module-edge answer names: the edges are read from the files of the
/// workspace only, so uses from outside it, and from files Git ignores, are not seen.
fn limits() -> Vec<Limit> {
    vec![
        Limit::OtherLanguage,
        Limit::ConsumerOutsideTheWorkspace,
        Limit::FileIgnoredByGit,
        Limit::MacroBody,
    ]
}
