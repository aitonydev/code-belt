use self::changes::{Changes, Previous};
use super::super::{Graph, ModuleEdgesRead, snapshot, typescript};
use super::changes;
use super::walk::dependents;
use crate::conventions;
use crate::question::{Ending, combine};
use crate::workspace;
use code_contract::{Gap, ModuleEdge, ReachDepth, Reached, WorkspacePath};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

pub(super) fn evidence(
    root: &Path,
    current: &mut ModuleEdgesRead,
    prior: Option<(&Previous, Graph)>,
) -> Result<(String, u32), Ending> {
    let Some((previous, prior)) = prior else {
        return Ok((
            snapshot(root, &current.read)?,
            u32::try_from(current.read.len()).unwrap_or(u32::MAX),
        ));
    };
    let before = workspace::snapshot_name(&prior.read);
    let (immutable, live): (BTreeMap<_, _>, BTreeMap<_, _>) = prior
        .read
        .into_iter()
        .partition(|(file, _)| previous.files.contains_key(file));
    combine(&mut current.read, live)?;
    current.gaps.extend(prior.gaps);
    current.may_compile_unseen |= prior.may_compile_unseen;
    let live = snapshot(root, &current.read)?;
    let count = current.read.len()
        + immutable
            .keys()
            .filter(|file| !current.read.contains_key(*file))
            .count();
    let name = blake3::hash(format!("{before}:{live}").as_bytes())
        .to_hex()
        .to_string();
    Ok((name, u32::try_from(count).unwrap_or(u32::MAX)))
}

pub(super) fn merge_reach(
    reached: &mut Vec<Reached>,
    edges: &[ModuleEdge],
    previous: &Previous,
    changes: &Changes,
    depth: ReachDepth,
) {
    reached.extend(
        dependents(edges, &previous.roots, &changes.files, depth)
            .into_iter()
            .map(|entry| Reached { before: true, ..entry }),
    );
    reached
        .sort_by(|left, right| (left.depth, left.via.file(), left.before).cmp(&(right.depth, right.via.file(), right.before)));
    let mut seen = BTreeSet::new();
    reached.retain(|entry| seen.insert(entry.via.file().clone()));
}

/// Compare the file closure. Keep native edge locations and identify disagreements by file.
pub(super) fn second_method(root: &Path, file: &WorkspacePath, reached: &[Reached], stop: &dyn Fn() -> bool) -> Vec<Gap> {
    let mut impact = match conventions::reach::read(root, file, stop) {
        Ok(impact) => impact,
        Err(gap) => return vec![gap],
    };
    impact.files.remove(file);
    let native: BTreeSet<_> = reached
        .iter()
        .map(|entry| entry.via.file().clone())
        .collect();
    let first = Box::new(typescript::origin());
    let second = Box::new(impact.origin);
    native
        .symmetric_difference(&impact.files)
        .map(|file| Gap::SourcesDisagree { file: file.clone(), at: Vec::new(), first: first.clone(), second: second.clone() })
        .collect()
}
