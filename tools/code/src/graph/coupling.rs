//! Coupling of the modules of a scope, including dependencies and consumers outside that scope.

use std::collections::BTreeSet;

use code_contract::{EvidenceSource, Gap, Origin, ProbeClass, ProbeSite, Provider, SitePlace, WorkspacePath};

mod cycles;

use self::cycles::Cycles;
use super::Graph;
use super::adjacency::neighbors;
use super::probe::ProbeGraph;
use crate::Code;
use crate::question::{Ending, Judged, answer_failed};

impl Code {
    pub(crate) fn judge_coupling(&self, requested: Option<&WorkspacePath>, stop: &dyn Fn() -> bool) -> Result<Judged, Ending> {
        let probe = ProbeGraph::read(self.workspace(), requested, stop)?;
        let sites = classify(&probe.examined, probe.paths.iter(), &probe.graph, stop)?;
        Ok(probe.finish(sites, Vec::new()))
    }
}

fn classify<'a>(
    examined: &[WorkspacePath],
    files: impl Iterator<Item = &'a WorkspacePath>,
    graph: &'a Graph,
    stop: &dyn Fn() -> bool,
) -> Result<Vec<ProbeSite>, Ending> {
    let bad: BTreeSet<_> = graph
        .gaps
        .iter()
        .filter_map(|gap| match gap {
            Gap::UnparsedFile { file, .. } => Some(file),
            _ => None,
        })
        .collect();
    let neighbors = neighbors(files, &graph.edges);
    let cycles = Cycles::read(&neighbors, stop)?;
    let origin = Origin {
        source: EvidenceSource::ModuleGraph,
        program: Provider { name: "code-belt".to_owned(), version: env!("CARGO_PKG_VERSION").to_owned() },
    };
    examined
        .iter()
        .filter(|file| !bad.contains(file))
        .map(|file| {
            Ending::check_stop(stop)?;
            let adjacent = neighbors
                .get(file)
                .ok_or_else(|| answer_failed(format!("the graph did not retain {file}")))?;
            Ok(ProbeSite {
                file: file.clone(),
                place: SitePlace::Module {},
                class: ProbeClass::Coupling {
                    incoming: peers(&adjacent.incoming, file),
                    outgoing: peers(&adjacent.outgoing, file),
                    cycle_members: cycles.members_of(file),
                },
                origin: origin.clone(),
            })
        })
        .collect()
}

fn peers(neighbors: &BTreeSet<&WorkspacePath>, file: &WorkspacePath) -> Vec<WorkspacePath> {
    neighbors
        .iter()
        .copied()
        .filter(|other| *other != file)
        .cloned()
        .collect()
}
