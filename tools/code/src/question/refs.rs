//! What refers to a symbol: the question of `refs`, answered by the language's provider and by
//! the files that the candidates name.

use std::collections::BTreeMap;
use std::num::NonZeroU32;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use ait_core::Outcome;
use code_contract::{
    CompilerRegistration, Declaration, Gap, Provider as ProviderInfo, ReachDepth, Refs, RefsSymbolOutcome, Selector, Span,
    SymbolName, Usage, WorkspacePath, admit_depth,
};

use crate::answer::{self, Examined, Target};
use crate::graph::rust_binding_gaps;
use crate::provider::{LOAD_BOUND, Language, Provider, Question};
use crate::session::service;
use crate::shown::PlaceFacts;
use crate::{Code, Phases, shown};

use super::selection::ReferenceScope;
use super::{Ending, Selection, answer_failed, settled, settled_answer, steady};

impl Code {
    /// What refers to a symbol. `stop` is asked between the steps of the work and while a
    /// request waits; when it says yes, the server is ended and the outcome is cancelled.
    pub fn refs(&self, request: &Refs, stop: impl Fn() -> bool) -> RefsSymbolOutcome {
        if let Err(refusal) = request.target.symbol() {
            return Outcome::Refused { refusal };
        }
        let question = || service::Question::Refs(request.clone());
        if let Some(outcome) = self.kept(question, &stop) {
            return settled_answer(Ok(outcome));
        }
        settled_answer(steady(|| {
            match self.timed(request, &stop, LOAD_BOUND, &mut Phases::host()) {
                Outcome::Refused { refusal } => Err(refusal.into()),
                outcome => Ok(outcome),
            }
        }))
    }

    /// Only the compiler and syntax inputs to symbol reach. Never publish a
    /// seed as an indexed reference answer. Reach reads conventions once,
    /// after discovering all affected files.
    pub(crate) fn reach_seed(&self, target: &Selector, depth: ReachDepth, stop: &dyn Fn() -> bool) -> RefsSymbolOutcome {
        let request = Refs { expect: None, target: target.clone(), usage: None, depth: None };
        settled_answer(self.answer(
            &request,
            stop,
            LOAD_BOUND,
            &mut Phases::host(),
            ReferenceScope::Reach(depth),
        ))
    }

    /// The answer of `refs` to a request: its one level, or its call chain when it asks for more
    /// levels than one.
    pub(crate) fn timed(
        &self,
        request: &Refs,
        stop: &dyn Fn() -> bool,
        load_bound: Duration,
        phases: &mut Phases,
    ) -> RefsSymbolOutcome {
        match admit_depth(request.usage, request.depth) {
            Ok(Some(depth)) => self.refs_chain(request, depth, stop, phases),
            Ok(None) => settled(self.answer(request, stop, load_bound, phases, ReferenceScope::Target)),
            Err(refusal) => Outcome::Refused { refusal },
        }
    }

    fn answer(
        &self,
        request: &Refs,
        stop: &dyn Fn() -> bool,
        load_bound: Duration,
        phases: &mut Phases,
        scope: ReferenceScope,
    ) -> Result<RefsSymbolOutcome, Ending> {
        let symbol @ (file, name, _) = request.target.symbol()?;
        let mut selection = Selection::read(&self.workspace, symbol, stop, phases, scope)?;

        let indexed = match scope {
            ReferenceScope::Target => {
                crate::index::ReferenceSnapshot::read(self.index_home.as_deref(), &self.workspace, request)
            }
            _ => None,
        };
        if indexed.is_some() {
            selection.view.capture(stop)?;
        }
        let ((record, registrations), provider_info) =
            self.ask_servers(&mut selection, (symbol, scope), load_bound, stop, phases)?;
        phases.mark("end the server");
        Ending::check_stop(stop)?;
        let runnables = record.runnables;
        selection.gaps.extend(runnables.gaps);
        let facts = selection.facts(&self.workspace, record.examined.keys());
        phases.mark("usages and holders");
        selection.gaps.extend(record.gaps);
        selection
            .view
            .observe(crate::workspace::Candidate::digests(&selection.candidates).into())?;
        selection.view.observe(record.named.into())?;
        let seen = selection.view.close(stop)?;
        phases.mark("second snapshot");
        let target = Target { file, name, declarations: &selection.declarations, shown: &selection.shown };
        let answer = ReferenceReading { target, facts: &facts, snapshot: seen.snapshot.clone(), provider: provider_info }
            .project(
                request,
                record.examined,
                selection.gaps,
                record.implementations,
            )
            .map(|(outcome, proof)| {
                let outcome = answer::with_compiler_registrations(outcome, registrations);
                let outcome = answer::with_limits(outcome, selection.language.profile().limits);
                let outcome = answer::with_runnables(outcome, runnables.runnables, &runnables.limits);
                let outcome = answer::with_framework_uses(outcome, &selection.frameworks, file);
                keep_deletion_proof(outcome, proof)
            })
            .inspect(|_| phases.mark("answer"))?;
        if let Some(snapshot) = indexed.filter(|_| !stop()) {
            snapshot.keep(&answer, seen);
        }
        Ok(answer)
    }

    /// Asks the server of the root, and then those of the nested Cargo workspaces it does not load.
    fn ask_servers(
        &self,
        selection: &mut Selection<'_>,
        (symbol, scope): (
            (&WorkspacePath, &SymbolName, Option<NonZeroU32>),
            ReferenceScope,
        ),
        load_bound: Duration,
        stop: &dyn Fn() -> bool,
        phases: &mut Phases,
    ) -> Result<
        (
            (crate::provider::Record, Vec<CompilerRegistration>),
            ProviderInfo,
        ),
        Ending,
    > {
        let mut answer = self.ask_provider_within(selection.language, load_bound, stop, |provider| {
            selection.ask(provider, &self.workspace, symbol, scope, stop, phases)
        })?;
        if selection.language == Language::Rust {
            self.settle_nested(
                selection.question(symbol.0, stop),
                &mut answer.0.0,
                load_bound,
            )?;
        }
        Ok(answer)
    }
}

impl Selection<'_> {
    fn ask(
        &mut self,
        provider: &mut Provider,
        root: &Path,
        symbol @ (file, ..): (&WorkspacePath, &SymbolName, Option<NonZeroU32>),
        scope: ReferenceScope,
        stop: &dyn Fn() -> bool,
        phases: &mut Phases,
    ) -> Result<(crate::provider::Record, Vec<CompilerRegistration>), Ending> {
        phases.mark("start the server");
        let (registrations, read) = self.read_rust_target(root, symbol, provider, stop)?;
        let mut record = provider.ask(
            self.question(file, stop),
            phases,
            &mut crate::provider::Evidence::default(),
        )?;
        Examined::check_project_definitions(
            &self.alternate.different,
            &mut record.examined,
            &mut record.gaps,
        );
        if matches!(scope, ReferenceScope::Reach(ReachDepth::Direct)) {
            self.gaps
                .extend(rust_binding_gaps(root, provider, &record, stop)?);
        }
        super::combine(&mut record.named, read)?;
        Ok((record, registrations))
    }

    fn question<'q>(&'q self, file: &'q WorkspacePath, stop: &'q dyn Fn() -> bool) -> Question<'q> {
        Question {
            target_file: file,
            name: self.spelled,
            declarations: &self.declarations,
            candidates: &self.candidates,
            projection: crate::provider::Projection::References,
            view: (self.language == Language::TypeScript).then_some(&self.view),
            stop,
        }
    }

    fn read_rust_target(
        &mut self,
        root: &Path,
        symbol @ (file, ..): (&WorkspacePath, &SymbolName, Option<NonZeroU32>),
        provider: &mut Provider,
        stop: &dyn Fn() -> bool,
    ) -> Result<(Vec<CompilerRegistration>, crate::workspace::Digests), Ending> {
        self.declare_unseen(symbol, provider, stop)?;
        if !provider.serves(Language::Rust) || provider.not_ready().is_some() {
            return Ok(Default::default());
        }
        for candidate in self.candidates.values_mut() {
            crate::workspace::Occurrence::rust_tokens(&mut candidate.occurrences, &candidate.text).map_err(answer_failed)?;
        }
        if let Some(target) = self.candidates.get(file) {
            crate::workspace::Occurrence::rust_tokens(&mut self.declarations, &target.text).map_err(answer_failed)?;
            let outline = crate::syntax::outline::outline(&target.text, file).unwrap_or_default();
            self.shown = shown::Text::new(file, &target.text)
                .shown(&outline, &self.declarations)
                .map_err(answer_failed)?;
            let attributes = crate::graph::rust_attribute_coverage(root, file, &target.text, stop)?;
            let registrations = attributes.registrations_for(self.declarations.iter().map(|at| at.start_byte));
            self.gaps
                .extend(attributes.gaps_for(self.declarations.iter().map(|at| at.start_byte)));
            return Ok((registrations, attributes.read));
        }
        Ok(Default::default())
    }
}

/// The evidence shared by the full reference judgment and its usage-limited view.
struct ReferenceReading<'a> {
    target: Target<'a>,
    facts: &'a BTreeMap<WorkspacePath, Arc<PlaceFacts>>,
    snapshot: String,
    provider: ProviderInfo,
}

impl ReferenceReading<'_> {
    fn project(
        self,
        request: &Refs,
        examined: BTreeMap<WorkspacePath, Vec<Examined>>,
        mut gaps: Vec<Gap>,
        implementations: Vec<Declaration>,
    ) -> Result<(RefsSymbolOutcome, Option<RefsSymbolOutcome>), Ending> {
        let proof = request
            .expect
            .zip(request.usage)
            .map(|_| {
                answer::refs(
                    self.target,
                    examined.clone(),
                    self.facts,
                    Vec::new(),
                    self.snapshot.clone(),
                    self.provider.clone(),
                    Vec::new(),
                )
            })
            .transpose()
            .map_err(answer_failed)?;
        let displayed = of_usage(examined, self.facts, request.usage, &mut gaps);
        let outcome = answer::refs(
            self.target,
            displayed,
            self.facts,
            gaps,
            self.snapshot,
            self.provider,
            implementations,
        )
        .map_err(answer_failed)?;
        Ok((outcome, proof))
    }
}

/// A usage filter changes the listing, but cannot hide a dependency or a gap from deletion.
fn keep_deletion_proof(mut outcome: RefsSymbolOutcome, proof: Option<RefsSymbolOutcome>) -> RefsSymbolOutcome {
    let (witness, gaps) = match proof {
        Some(Outcome::Answered { value, .. }) => (value.dependency_span().cloned(), Vec::new()),
        Some(Outcome::Incomplete { value, coverage }) => (value.dependency_span().cloned(), coverage.gaps().to_vec()),
        Some(other) => return other,
        None => return outcome,
    };
    keep_dependency(&mut outcome, witness);
    let displayed_gaps = match &outcome {
        Outcome::Incomplete { coverage, .. } => coverage.gaps(),
        _ => &[],
    };
    let extra = gaps
        .into_iter()
        .filter(|gap| !displayed_gaps.contains(gap))
        .collect();
    answer::with_gaps(outcome, extra)
}

fn keep_dependency(outcome: &mut RefsSymbolOutcome, witness: Option<Span>) {
    let (Outcome::Answered { value, .. } | Outcome::Incomplete { value, .. }) = outcome else {
        return;
    };
    if value.dependency_span().is_none() {
        value.unfiltered_dependency = witness;
    }
}

/// The occurrences of one usage, when the request names one. A file whose syntax was not read
/// cannot say which usage its occurrences have, so none of its occurrences is a member of the
/// population, and the answer names the file as a gap.
fn of_usage(
    examined: BTreeMap<WorkspacePath, Vec<Examined>>,
    facts: &BTreeMap<WorkspacePath, Arc<PlaceFacts>>,
    usage: Option<Usage>,
    gaps: &mut Vec<Gap>,
) -> BTreeMap<WorkspacePath, Vec<Examined>> {
    let Some(usage) = usage else {
        return examined;
    };
    examined
        .into_iter()
        .filter_map(|(file, occurrences)| {
            let Some(facts) = facts.get(&file) else {
                gaps.push(answer::no_verdict(
                    file,
                    occurrences
                        .iter()
                        .map(|found| found.occurrence.position)
                        .collect(),
                    "its syntax was not read, so the usage of its occurrences is not known".to_owned(),
                ));
                return None;
            };
            let kept = occurrences
                .into_iter()
                // A masked import can introduce a local alias whose calls the provider never listed.
                .filter(|found| {
                    matches!(found.said, answer::Said::Failed(_)) || facts.usage_at(found.occurrence.start_byte) == usage
                })
                .collect();
            Some((file, kept))
        })
        .collect()
}
