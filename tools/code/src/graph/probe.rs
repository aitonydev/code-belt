//! A workspace graph with the files selected by a probe.

use std::path::Path;

use code_contract::{ProbeGap, ProbeSite, Refusal, WorkspacePath};

use super::{Graph, limits, physical_file, source};
use crate::question::{Ending, Judged};
use crate::workspace;

pub(super) struct ProbeGraph {
    pub(super) graph: Graph,
    pub(super) paths: Vec<WorkspacePath>,
    pub(super) examined: Vec<WorkspacePath>,
}

impl ProbeGraph {
    pub(super) fn read(root: &Path, requested: Option<&WorkspacePath>, stop: &dyn Fn() -> bool) -> Result<Self, Ending> {
        let scope = requested
            .map(|requested| {
                physical_file(root, requested).map_err(|reason| Refusal::TargetFileNotRead { file: requested.clone(), reason })
            })
            .transpose()?;
        let (mut sources, gaps) = workspace::sources(root, None)?;
        if let Some(scope) = &scope
            && root.join(scope.as_str()).is_file()
            && !sources.contains_key(scope)
        {
            sources.insert(scope.clone(), source(root, scope)?);
        }
        let graph = Graph::read(root, &sources, gaps, stop)?;
        let paths: Vec<_> = sources.into_keys().collect();
        let examined = paths
            .iter()
            .filter(|path| {
                scope
                    .as_ref()
                    .is_none_or(|scope| Path::new(path.as_str()).starts_with(scope.as_str()))
            })
            .cloned()
            .collect();
        Ok(Self { graph, paths, examined })
    }

    pub(super) fn finish(self, sites: Vec<ProbeSite>, mut gaps: Vec<ProbeGap>) -> Judged {
        gaps.extend(
            self.graph
                .gaps
                .into_iter()
                .map(|gap| ProbeGap::Source { gap }),
        );
        Judged { examined: self.examined, sites, limits: limits(), read: self.graph.read, gaps }
    }
}
