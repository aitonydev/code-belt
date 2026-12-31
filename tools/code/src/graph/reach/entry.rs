use self::changes::Changes;
use super::super::{Graph, ModuleEdgesRead, packages, rust};
use super::changes;
use super::configured;
use super::evidence::{evidence, merge_reach, second_method};
use super::inventory::inventory;
use super::settle::{leave_out, settle};
use super::walk::{reached, rust_inputs, tests, with_limits};
use crate::provider::Language;
use crate::question::{Ending, settled_answer, steady};
use crate::session::service;
use crate::workspace;
use crate::{Code, conventions};
use code_contract::{AnswerBasis, Reach, ReachAnswer, ReachOutcome, Reached, WorkspacePath};
use std::collections::BTreeSet;
use std::path::Path;

fn languages(files: &BTreeSet<WorkspacePath>) -> BTreeSet<Language> {
    files
        .iter()
        .filter_map(|file| Language::of(Path::new(file.as_str())))
        .collect()
}

/// The changed files and every file that a change reaches.
fn affected<'f>(changed: &'f BTreeSet<WorkspacePath>, reached: &'f [Reached]) -> BTreeSet<&'f WorkspacePath> {
    changed
        .iter()
        .chain(reached.iter().map(|entry| entry.via.file()))
        .collect()
}

impl Code {
    /// The declarations, files and tests that a change set reaches.
    pub(crate) fn reach(&self, request: &Reach, stop: impl Fn() -> bool) -> ReachOutcome {
        let question = || service::Question::Reach(request.clone());
        if let Some(outcome) = self.kept(question, &stop) {
            return settled_answer(Ok(outcome));
        }
        settled_answer(steady(|| {
            configured::read(self, request, &stop).and_then(|answer| answer.map_or_else(|| self.read_reach(request, &stop), Ok))
        }))
    }

    fn read_reach(&self, request: &Reach, stop: &dyn Fn() -> bool) -> Result<ReachOutcome, Ending> {
        let root = self.workspace();
        let (mut sources, gaps) = workspace::sources(root, None)?;
        let inputs = rust_inputs(&request.change, &sources)
            .then(|| workspace::capture(root, stop))
            .flatten();
        let changes = Changes::read(self, request, &mut sources, stop)?;
        let relation = rust::Evidence::for_reach(request);
        let mut graph = Graph::read_for(root, &sources, gaps, stop, relation)?;
        let seeds = languages(&changes.files);
        packages::add(root, &sources, &seeds, &mut graph, stop)?;
        let mut edges = ModuleEdgesRead::from(graph);
        let mut reached = reached(&edges.edges, &changes, request.depth);
        let second = changes
            .typescript_seed(&sources, request.depth)
            .map(|file| second_method(root, file, &reached, stop));
        let previous = changes.previous.as_ref();
        let prior = previous
            .map(|tree| {
                let graph = tree.graph(root, &sources, stop)?;
                merge_reach(&mut reached, &graph.edges, tree, &changes, request.depth);
                Ok::<_, Ending>(graph)
            })
            .transpose()?;
        let affected = affected(&changes.files, &reached);
        let (frameworks, convention_gaps) = conventions::for_sources(root, affected.iter().copied(), stop);
        Ending::check_stop(stop)?;
        let tests = tests(&changes.files, &reached, &sources, &edges.tests);
        let coverage = inventory(&changes, &edges, prior.as_ref(), request.depth);
        let (mut snapshot, population) = evidence(root, &mut edges, previous.zip(prior))?;
        let framework_uses = frameworks.uses_where(|file| affected.contains(file));
        let mut gaps = edges.gaps;
        gaps.extend(changes.gaps);
        gaps.extend(second.into_iter().flatten());
        gaps.extend(convention_gaps);
        if let Some(inventory) = &coverage {
            gaps.extend(inventory.verify(root, &mut snapshot, inputs, stop)?);
        }
        super::direct::scope(root, request, &affected, &sources, &mut gaps);
        let (gaps, left_out) = leave_out(gaps, &changes.files, edges.may_compile_unseen);
        let limits = changes
            .limits
            .into_iter()
            .chain(frameworks.limits().iter().cloned())
            .chain(packages::limits(&seeds));
        let answer = ReachAnswer {
            changed: changes.declarations,
            reached,
            tests,
            framework_uses,
            left_out,
            closure: None,
            basis: AnswerBasis { limits: with_limits(limits), snapshot },
        };
        settle(request, answer, coverage, population, gaps)
    }
}
