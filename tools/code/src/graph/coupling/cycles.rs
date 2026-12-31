//! Strongly connected modules, computed against both edge directions.

use std::collections::{BTreeMap, BTreeSet};

use code_contract::WorkspacePath;

use crate::graph::adjacency::Neighbors;
use crate::question::Ending;

/// Strongly connected components are found in two passes, each over the same edges. Both walks
/// use a work list instead of recursion, so a long import chain does not grow the call stack.
#[derive(Default)]
pub(super) struct Cycles<'a> {
    membership: BTreeMap<&'a WorkspacePath, usize>,
    groups: Vec<Vec<&'a WorkspacePath>>,
}

impl<'a> Cycles<'a> {
    pub(super) fn read(neighbors: &Neighbors<'a>, stop: &dyn Fn() -> bool) -> Result<Self, Ending> {
        let order = finished(neighbors, stop)?;
        let mut seen = BTreeSet::new();
        let mut cycles = Self::default();
        for file in order.into_iter().rev() {
            if seen.contains(file) {
                continue;
            }
            let mut component = incoming_component(file, neighbors, &mut seen, stop)?;
            let self_loop = neighbors
                .get(file)
                .is_some_and(|at| at.outgoing.contains(file));
            if component.len() == 1 && !self_loop {
                continue;
            }
            component.sort_unstable();
            cycles
                .membership
                .extend(component.iter().map(|&at| (at, cycles.groups.len())));
            cycles.groups.push(component);
        }
        Ok(cycles)
    }

    pub(super) fn members_of(&self, file: &WorkspacePath) -> Vec<WorkspacePath> {
        self.membership
            .get(file)
            .into_iter()
            .filter_map(|&index| self.groups.get(index))
            .flatten()
            .copied()
            .cloned()
            .collect()
    }
}

fn finished<'a>(neighbors: &Neighbors<'a>, stop: &dyn Fn() -> bool) -> Result<Vec<&'a WorkspacePath>, Ending> {
    let mut seen = BTreeSet::new();
    let mut order = Vec::new();
    let mut pending: Vec<_> = neighbors.keys().rev().map(|&file| (file, false)).collect();
    while let Some((at, expanded)) = pending.pop() {
        Ending::check_stop(stop)?;
        if expanded {
            order.push(at);
        } else if seen.insert(at) {
            pending.push((at, true));
            pending.extend(
                neighbors
                    .get(at)
                    .into_iter()
                    .flat_map(|at| &at.outgoing)
                    .map(|&path| (path, false)),
            );
        }
    }
    Ok(order)
}

fn incoming_component<'a>(
    file: &'a WorkspacePath,
    neighbors: &Neighbors<'a>,
    seen: &mut BTreeSet<&'a WorkspacePath>,
    stop: &dyn Fn() -> bool,
) -> Result<Vec<&'a WorkspacePath>, Ending> {
    let mut component = Vec::new();
    let mut pending = vec![file];
    while let Some(at) = pending.pop() {
        Ending::check_stop(stop)?;
        if seen.insert(at) {
            component.push(at);
            pending.extend(
                neighbors
                    .get(at)
                    .into_iter()
                    .flat_map(|at| &at.incoming)
                    .copied(),
            );
        }
    }
    Ok(component)
}
