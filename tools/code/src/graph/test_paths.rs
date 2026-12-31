//! Files a test module can reach. An edge here does not establish a particular tested symbol.

use std::collections::{BTreeMap, BTreeSet};

use code_contract::{FileRole, Gap, Limit, WorkspacePath};

use super::Graph;
use super::adjacency::{Neighbors, neighbors};
use crate::question::Ending;
use crate::workspace;

pub(crate) struct TestPaths {
    pub(crate) roots: BTreeSet<WorkspacePath>,
    pub(crate) reached: BTreeSet<WorkspacePath>,
    pub(crate) read: BTreeMap<WorkspacePath, blake3::Hash>,
    pub(crate) gaps: Vec<Gap>,
}

impl TestPaths {
    pub(crate) fn read(view: &workspace::View, stop: &dyn Fn() -> bool) -> Result<Self, Ending> {
        let (sources, gaps) = view.sources(None, stop)?;
        let mut graph = Graph::read(view.root(), &sources, gaps, stop)?;
        graph.tests.extend(
            sources
                .keys()
                .filter(|file| FileRole::of(file) == FileRole::Test)
                .cloned(),
        );
        let reached = descendants(&neighbors(sources.keys(), &graph.edges), &graph.tests, stop)?;
        Ok(Self { roots: graph.tests, reached, read: graph.read, gaps: graph.gaps })
    }

    pub(crate) fn limits() -> Vec<Limit> {
        super::limits()
    }
}

fn descendants(
    graph: &Neighbors<'_>,
    roots: &BTreeSet<WorkspacePath>,
    stop: &dyn Fn() -> bool,
) -> Result<BTreeSet<WorkspacePath>, Ending> {
    let mut found = BTreeSet::new();
    let mut pending: Vec<_> = roots.iter().collect();
    while let Some(file) = pending.pop() {
        Ending::check_stop(stop)?;
        if found.insert(file) {
            pending.extend(
                graph
                    .get(file)
                    .into_iter()
                    .flat_map(|entry| &entry.outgoing)
                    .copied(),
            );
        }
    }
    Ok(found.into_iter().cloned().collect())
}
