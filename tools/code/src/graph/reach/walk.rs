use self::changes::{Changes, Start};
use super::super::limits;
use super::changes;
use super::inventory::affects_rust;
use crate::provider::Language;
use crate::workspace::Sources;
use code_contract::{ChangeSet, FileRole, Limit, ModuleEdge, ReachDepth, Reached, ReachedVia, WorkspacePath};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::num::NonZeroU32;

pub(super) fn rust_inputs(change: &ChangeSet, sources: &Sources) -> bool {
    match change {
        ChangeSet::Symbol { file, .. } => affects_rust(file),
        ChangeSet::Files { files } => files.iter().all(affects_rust),
        ChangeSet::Staged { .. } | ChangeSet::Range { .. } => sources
            .values()
            .any(|(language, _)| *language == Language::Rust),
    }
}

/// The limits of the module graph, with the limits that the reading of a changed symbol names.
pub(super) fn with_limits(extra: impl IntoIterator<Item = Limit>) -> Vec<Limit> {
    let mut all = limits();
    for limit in extra {
        if !all.contains(&limit) {
            all.push(limit);
        }
    }
    all
}

/// The files that a change reaches, sorted by depth and file. A changed symbol reaches the files
/// that refer to it at depth one. With transitive depth, the dependents of those files follow at
/// the next depth. A file that only depends on the symbol's declaration is not reached.
pub(super) fn reached(edges: &[ModuleEdge], changes: &Changes, depth: ReachDepth) -> Vec<Reached> {
    let mut found = match &changes.start {
        Start::Files => dependents(edges, &changes.files, &changes.files, depth),
        Start::Symbol { referring } => {
            let mut found = referring.clone();
            if depth == ReachDepth::Transitive {
                let roots: BTreeSet<WorkspacePath> = referring
                    .iter()
                    .map(|entry| entry.via.file().clone())
                    .collect();
                let excluded: BTreeSet<WorkspacePath> = roots.union(&changes.files).cloned().collect();
                found.extend(
                    dependents(edges, &roots, &excluded, depth)
                        .into_iter()
                        .map(|entry| Reached { depth: entry.depth.saturating_add(1), ..entry }),
                );
            }
            found
        }
    };
    found.sort_by(|left, right| (left.depth, left.via.file()).cmp(&(right.depth, right.via.file())));
    found
}

/// The files that depend on the roots, breadth first, each reached once by its first edge. Direct
/// depth stops at the roots' own dependents. Files in `excluded` are never reached.
pub(super) fn dependents(
    edges: &[ModuleEdge],
    roots: &BTreeSet<WorkspacePath>,
    excluded: &BTreeSet<WorkspacePath>,
    depth: ReachDepth,
) -> Vec<Reached> {
    let mut incoming = BTreeMap::<_, Vec<_>>::new();
    for edge in edges {
        incoming.entry(&edge.to).or_default().push(edge);
    }
    let mut seen: BTreeSet<_> = excluded.iter().collect();
    let mut queue: VecDeque<_> = roots.iter().map(|file| (file, NonZeroU32::MIN)).collect();
    let mut found = Vec::new();
    while let Some((file, distance)) = queue.pop_front() {
        for edge in incoming
            .get(file)
            .into_iter()
            .flatten()
            .filter(|edge| seen.insert(edge.from.file()))
        {
            let dependent = edge.from.file();
            found.push(Reached { via: ReachedVia::Edge((*edge).clone()), depth: distance, before: false });
            queue.extend((depth == ReachDepth::Transitive).then_some((dependent, distance.saturating_add(1))));
        }
    }
    found
}

/// The test files among the changed files and the files that reach them, when they are read.
pub(super) fn tests(
    roots: &BTreeSet<WorkspacePath>,
    reached: &[Reached],
    sources: &Sources,
    rust_tests: &BTreeSet<WorkspacePath>,
) -> Vec<WorkspacePath> {
    roots
        .iter()
        .chain(reached.iter().map(|entry| entry.via.file()))
        .filter(|file| (FileRole::of(file) == FileRole::Test || rust_tests.contains(*file)) && sources.contains_key(*file))
        .cloned()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}
