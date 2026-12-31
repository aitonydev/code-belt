//! The judgement of one declaration by the question of `refs`, and the record that `unused`
//! keeps of the judgements it has made.

use std::collections::BTreeMap;

use ait_core::Outcome;
use code_contract::{
    CompilerRegistration, Declaration, Gap, Limit, Provider as ProviderInfo, ShownDeclaration, SymbolName, UnusedAnswer,
    UnusedFile, WorkspacePath,
};

use crate::Phases;
use crate::answer::{self, Declared, Qualification, Second, Target, Verdict};
use crate::conventions::{self, Frameworks};
use crate::provider::{Evidence, Language, Named, Projection, Provider, Question};
use crate::workspace::{Candidate, Occurrence, Scan, Sources};

use super::{Ending, answer_failed};

/// Judges one declaration by the question of `refs`.
pub(super) fn judge(
    provider: &mut Provider,
    file: &WorkspacePath,
    named: &Named,
    (scan, declaration, limits): (&Scan, Occurrence, Vec<Gap>),
    evidence: &mut Evidence,
    judging: &mut Judging,
    stop: &dyn Fn() -> bool,
) -> Result<(), Ending> {
    let name = SymbolName::new(named.name.clone()).map_err(answer_failed)?;
    let candidates = &scan.candidates;
    let mut gaps = scan.gaps.clone();
    gaps.extend(limits);
    let declarations = [declaration];
    let shown = shown_to_a_framework(&judging.frameworks, file, candidates, &declarations)?;
    let question = Question {
        target_file: file,
        name: named.name.last().map_or("", String::as_str),
        declarations: &declarations,
        candidates,
        projection: judging.projection,
        view: None,
        stop,
    };
    if evidence.witnessed(file, named.place) {
        let runs = provider.runnables_for(&question, evidence)?;
        judging.keep_reads(runs.read)?;
        judging.runnables.extend(runs.runnables);
        judging.limits.extend(runs.limits);
        return Ok(());
    }
    let record = provider.ask(question, &mut Phases::host(), evidence)?;
    let target = Target { file, name: &name, declarations: &declarations, shown: &shown };
    let placed = declarations[0].span(file).map_err(answer_failed)?;
    let Some(refs) = judging.dependencies(provider, &target, candidates, record, gaps)? else {
        return Ok(());
    };
    let [declaration] = declarations;
    judging
        .judged
        .push(Declared { name, declaration: Declaration { span: placed, line_text: declaration.line_text }, refs });
    Ok(())
}

fn reached(frameworks: &Frameworks, target: &Target<'_>, candidates: &BTreeMap<WorkspacePath, Candidate>) -> bool {
    let (Some(source), Some(at)) = (candidates.get(target.file), target.declarations.first()) else {
        return false;
    };
    !answer::is_erased(target.shown)
        && frameworks
            .uses_where(|at| at == target.file)
            .iter()
            .any(|used| conventions::reaches(used, &source.text, at.start_byte))
}

/// What the declaration is, when a framework uses its file: that use reaches no type.
fn shown_to_a_framework(
    frameworks: &Frameworks,
    file: &WorkspacePath,
    candidates: &BTreeMap<WorkspacePath, Candidate>,
    declarations: &[Occurrence],
) -> Result<Vec<ShownDeclaration>, Ending> {
    if frameworks.uses_where(|used| used == file).is_empty() {
        return Ok(Vec::new());
    }
    candidates
        .get(file)
        .and_then(|read| Some((&read.text, crate::syntax::outline::kept(&read.text, file)?)))
        .map(|(text, outline)| crate::shown::Text::new(file, text).shown(&outline, declarations))
        .transpose()
        .map(Option::unwrap_or_default)
        .map_err(answer_failed)
}

impl Judging {
    fn dependencies(
        &mut self,
        provider: &Provider,
        target: &Target<'_>,
        candidates: &BTreeMap<WorkspacePath, Candidate>,
        record: crate::provider::Record,
        mut gaps: Vec<Gap>,
    ) -> Result<Option<answer::EvidenceOutcome>, Ending> {
        self.keep_reads(record.named)?;
        let runnables = record.runnables;
        gaps.extend(runnables.gaps);
        gaps.extend(record.gaps);
        // A convention gap may hide a use of this declaration, so no declaration is decided without it.
        gaps.extend(self.convention_gaps.iter().cloned());
        // Whether anything refers to it: no usage or holder is asked for.
        let native = provider.info();
        let judged = answer::reconcile(target, record.examined, &BTreeMap::new(), gaps).map_err(answer_failed)?;
        let (mut dependencies, mut gaps, population) = judged.dependencies(
            &record.implementations,
            !runnables.runnables.is_empty(),
            native,
            &runnables.limits,
        );
        self.runnables.extend(runnables.runnables);
        self.limits.extend(runnables.limits);
        if !dependencies.used {
            gaps.extend(self.frameworks.unread().iter().cloned());
        }
        dependencies
            .limits
            .extend_from_slice(self.frameworks.limits());
        dependencies.framework = reached(&self.frameworks, target, candidates);
        dependencies.used |= dependencies.framework;
        if !provider.serves(Language::Python) {
            dependencies.others = Vec::new();
        }
        if self.projection == Projection::Existence && dependencies.used {
            return Ok(None);
        }
        Ok(Some(Outcome::settle(dependencies, population, gaps)))
    }

    /// All native conversations have ended before secondary programs run.
    pub(super) fn qualify(&mut self, code: &crate::Code, stop: &dyn Fn() -> bool) -> Result<(), Ending> {
        for entry in &mut self.judged {
            Ending::check_stop(stop)?;
            let (value, population, mut gaps) = match &entry.refs {
                Outcome::Answered { value, coverage } => (value, coverage.population, Vec::new()),
                Outcome::Incomplete { value, coverage } => (value, coverage.population(), coverage.gaps().to_vec()),
                _ => continue,
            };
            let Qualification { gaps: extra, limits } = entry.secondary(value, code, &self.second, &self.built_names, stop);
            self.limits.extend(limits);
            if !extra.is_empty() {
                gaps.extend(extra);
                entry.refs = Outcome::settle(value.clone(), population, gaps);
            }
        }
        Ok(())
    }
}

impl Declared {
    fn secondary(
        &self,
        value: &answer::Dependencies,
        code: &crate::Code,
        second: &std::cell::OnceCell<Second>,
        built: &super::can_delete::BuiltNames,
        stop: &dyn Fn() -> bool,
    ) -> Qualification {
        let file = self.declaration.span.file();
        if Language::of(std::path::Path::new(file.as_str())) == Some(Language::TypeScript) {
            let second = second.get_or_init(|| conventions::dead_code::read_second(code.workspace(), stop, true));
            second.qualify(&Verdict {
                file,
                name: self.name.parts().last().map_or("", String::as_str),
                line: self.declaration.line_text.as_str(),
                at: vec![self.declaration.span.start()],
                native: &value.provider,
                unused: Some(!value.used),
            })
        } else {
            let uses = super::can_delete::ImplicitUses {
                name: &self.name,
                declarations: std::slice::from_ref(&self.declaration),
                others: &value.others,
            };
            Qualification { gaps: code.unlisted_uses(&uses, file, built, stop), limits: Vec::new() }
        }
    }
}

/// What `unused` has gathered so far.
#[derive(Default)]
pub(super) struct Judging {
    pub(super) compiler_registrations: Vec<CompilerRegistration>,
    pub(super) runnables: Vec<code_contract::Runnable>,
    pub(super) judged: Vec<Declared>,
    pub(super) unused_files: Vec<UnusedFile>,
    pub(super) gaps: Vec<Gap>,
    pub(super) providers: Vec<(Language, ProviderInfo)>,
    /// What the convention sources say the frameworks of the workspace reach.
    pub(super) frameworks: Frameworks,
    /// The gaps of the convention sources. The answer of each declaration and the verdict on each
    /// file carry them, so a declaration or a file with a known use is decided in spite of them.
    pub(super) convention_gaps: Vec<Gap>,
    /// What Fallow lists as unused, the second method of each TypeScript verdict.
    pub(super) second: std::cell::OnceCell<Second>,
    /// The limits that the second method brings to the declarations that stand as unused.
    pub(super) limits: Vec<Limit>,
    pub(super) projection: Projection,
    /// The names that Python files put together, read once for the whole question.
    pub(super) built_names: super::can_delete::BuiltNames,
    /// The digest of each file as it was first read.
    pub(super) snapshot: String,
    pub(super) changed: std::collections::BTreeSet<WorkspacePath>,
    pub(super) read: BTreeMap<WorkspacePath, blake3::Hash>,
}

impl Judging {
    pub(super) fn keep_reads(&mut self, reads: impl IntoIterator<Item = (WorkspacePath, blake3::Hash)>) -> Result<(), Ending> {
        for (file, digest) in reads {
            if self.read.get(&file).is_some_and(|prior| *prior != digest) {
                return Err(code_contract::Refusal::SnapshotChanged { file }.into());
            }
            self.read.insert(file, digest);
        }
        Ok(())
    }

    pub(super) fn answer(mut self, files: &Sources) -> code_contract::UnusedOutcome {
        self.runnables
            .sort_by(|left, right| left.declaration.cmp(&right.declaration));
        self.runnables.dedup();
        let snapshot = self.snapshot;
        let framework_uses = self.frameworks.uses_where(|file| files.contains_key(file));
        let limits: Vec<_> = self
            .frameworks
            .limits()
            .iter()
            .chain(&self.limits)
            .cloned()
            .collect();
        let population = u32::try_from(files.len()).unwrap_or(u32::MAX);
        answer::unused(
            self.judged,
            self.changed,
            self.gaps,
            population,
            UnusedAnswer {
                unused: Vec::new(),
                undecided: Vec::new(),
                unused_files: self.unused_files,
                snapshot,
                providers: self
                    .providers
                    .into_iter()
                    .map(|(_, provider)| provider)
                    .collect(),
                framework_uses,
                compiler_registrations: self.compiler_registrations,
                runnables: self.runnables,
                limits,
            },
        )
    }
}
