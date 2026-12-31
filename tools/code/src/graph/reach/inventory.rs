use self::changes::{Changes, Start};
use super::super::{Graph, ModuleEdgesRead};
use super::changes;
use crate::answer::closure::{Discharge, Partition, Relation, Target};
use crate::provider::Language;
use crate::question::{Ending, verify_inputs};
use crate::workspace;
use code_contract::{ClosureVerdict, Gap, Origin, ReachDepth, WorkspacePath};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

pub(super) struct Inventory {
    pub(super) anchor: WorkspacePath,
    pub(super) features: String,
    pub(super) required: BTreeSet<Partition>,
    pub(super) discharged: Vec<(Partition, Discharge)>,
}

pub(super) fn inventory(
    changes: &Changes,
    current: &ModuleEdgesRead,
    prior: Option<&Graph>,
    depth: ReachDepth,
) -> Option<Inventory> {
    let anchor = changes
        .files
        .first()
        .filter(|_| changes.files.iter().all(affects_rust))?;
    // rust-analyzer reads a Cargo workspace with every feature, so a target that requires
    // features is read as well (provider::client::options::quiescent_options).
    let mut inventory =
        Inventory { anchor: anchor.clone(), features: "all".to_owned(), required: BTreeSet::new(), discharged: Vec::new() };
    let reference = match changes.start {
        Start::Symbol { .. } => changes.declarations.first().map(|item| &item.origin),
        Start::Files => None,
    };
    inventory.sources(
        &current.rust_targets,
        &current.roots,
        &current.read,
        false,
        reference,
    );
    if let Some(prior) = prior {
        inventory.sources(&prior.rust_targets, &prior.roots, &prior.read, true, None);
        inventory.launches(prior.rust_targets.iter(), true);
    }
    let launches = current
        .rust_targets
        .iter()
        .filter(|_| reference.is_none() || depth == ReachDepth::Transitive);
    inventory.launches(launches, false);
    Some(inventory)
}

impl Inventory {
    pub(super) fn verify(
        &self,
        root: &Path,
        snapshot: &mut String,
        inputs: Option<workspace::Digests>,
        stop: &dyn Fn() -> bool,
    ) -> Result<Option<Gap>, Ending> {
        if let Some(inputs) = &inputs {
            let input_digest = workspace::snapshot_name(inputs);
            *snapshot = blake3::hash(format!("{snapshot}:{input_digest}").as_bytes())
                .to_hex()
                .to_string();
        }
        verify_inputs(root, &self.anchor, inputs, stop)
    }

    pub(super) fn sources(
        &mut self,
        targets: &BTreeMap<Target, Origin>,
        visited: &BTreeSet<WorkspacePath>,
        read: &BTreeMap<WorkspacePath, blake3::Hash>,
        before: bool,
        reference: Option<&Origin>,
    ) {
        for (target, cargo) in targets {
            let partition = Partition {
                target: target.clone(),
                before,
                relation: reference.map_or(Relation::ModuleDependencies, |_| Relation::SymbolReferences),
            };
            if visited.contains(&target.root) && read.contains_key(&target.root) {
                self.discharged.push((
                    partition.clone(),
                    Discharge { origin: reference.unwrap_or(cargo).clone(), verdict: ClosureVerdict::Resolved },
                ));
            }
            self.required.insert(partition);
        }
    }

    fn launches<'a>(&mut self, targets: impl Iterator<Item = (&'a Target, &'a Origin)> + Clone, before: bool) {
        let no_binary = !targets.clone().any(|(target, _)| target.is("bin"));
        for (target, cargo) in targets.filter(|(target, _)| target.is("test")) {
            let partition = Partition { target: target.clone(), before, relation: Relation::ProcessLaunch };
            if no_binary {
                self.discharged.push((
                    partition.clone(),
                    Discharge { origin: cargo.clone(), verdict: ClosureVerdict::Excluded },
                ));
            }
            self.required.insert(partition);
        }
    }
}

/// Whether a change to the file can change the Rust module graph: a Rust source or a Cargo manifest.
pub(super) fn affects_rust(file: &WorkspacePath) -> bool {
    let path = Path::new(file.as_str());
    Language::of(path) == Some(Language::Rust)
        || matches!(
            path.file_name().and_then(|name| name.to_str()),
            Some("Cargo.toml" | "Cargo.lock")
        )
}
