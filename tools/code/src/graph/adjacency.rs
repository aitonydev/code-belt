//! The distinct file pairs of the module graph, indexed in both directions.

use std::collections::{BTreeMap, BTreeSet};

use code_contract::{ModuleEdge, WorkspacePath};

pub(super) type Neighbors<'a> = BTreeMap<&'a WorkspacePath, NeighborsOf<'a>>;

#[derive(Default)]
pub(super) struct NeighborsOf<'a> {
    pub(super) incoming: BTreeSet<&'a WorkspacePath>,
    pub(super) outgoing: BTreeSet<&'a WorkspacePath>,
}

pub(super) fn neighbors<'a>(files: impl Iterator<Item = &'a WorkspacePath>, edges: &'a [ModuleEdge]) -> Neighbors<'a> {
    let mut by_file: Neighbors<'a> = files.map(|file| (file, NeighborsOf::default())).collect();
    for edge in edges {
        let from = edge.from.file();
        let to = &edge.to;
        by_file.entry(from).or_default().outgoing.insert(to);
        by_file.entry(to).or_default().incoming.insert(from);
    }
    by_file
}
