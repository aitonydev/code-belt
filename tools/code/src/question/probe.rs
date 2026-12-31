//! One probe question: its population and the answer that settles it.
//! A gap in the population makes the answer incomplete, never clean.

use std::collections::BTreeMap;

use ait_core::Outcome;
use code_contract::{
    AnswerBasis, Gap, Limit, LineText, Probe, ProbeAnswer, ProbeClass, ProbeGap, ProbeName, ProbeOutcome, ProbeSite, SitePlace,
    Span, WorkspacePath,
};

use crate::provider::Language;
use crate::session::service;
use crate::{Code, shown, syntax, workspace};

use super::ending::{Attempt, with_retries};
use super::probe_population::place;
use super::{Ending, unchanged};

/// What a probe judged: the population it examined, its sites, its limits, and the digests and
/// gaps that its answer rests on.
pub(crate) struct Judged {
    pub(crate) examined: Vec<WorkspacePath>,
    pub(crate) sites: Vec<ProbeSite>,
    pub(crate) limits: Vec<Limit>,
    pub(crate) read: BTreeMap<WorkspacePath, blake3::Hash>,
    pub(crate) gaps: Vec<ProbeGap>,
}

impl Judged {
    /// Judges nothing yet: the digests and the gaps of a population that is read.
    pub(super) const fn begin(read: BTreeMap<WorkspacePath, blake3::Hash>, gaps: Vec<ProbeGap>) -> Self {
        Self { examined: Vec::new(), sites: Vec::new(), limits: Vec::new(), read, gaps }
    }

    fn limit(&mut self, limit: Limit) {
        if !self.limits.contains(&limit) {
            self.limits.push(limit);
        }
    }

    /// Names a file that the probe could not parse, as a gap.
    pub(crate) fn unparsed(&mut self, file: &WorkspacePath) {
        self.gaps
            .push(ProbeGap::Source { gap: Gap::UnparsedFile { file: file.clone(), origin: syntax::origin_for(file) } });
    }

    /// Names a judged place that the text does not place, as a gap.
    pub(crate) fn unplaced(&mut self, file: &WorkspacePath, reason: String) {
        self.gaps
            .push(ProbeGap::Unclassified { file: file.clone(), at: Vec::new(), reason });
    }

    /// Preserve the location even when the probe cannot classify a syntax site.
    pub(super) fn unclassified(&mut self, file: &WorkspacePath, text: &str, (start, end): (usize, usize), reason: &str) {
        let at = place(&shown::Text::new(file, text), text, start, end).map_or_default(|(span, _)| vec![span.start()]);
        self.gaps
            .push(ProbeGap::Unclassified { file: file.clone(), at, reason: reason.to_owned() });
    }

    /// Records a site at the bytes of a TypeScript or JavaScript file, placed as `place_as` says.
    pub(crate) fn site(
        &mut self,
        file: &WorkspacePath,
        text: &str,
        (start, end): (usize, usize),
        place_as: fn(Span, LineText) -> SitePlace,
        class: ProbeClass,
    ) {
        match place(&shown::Text::new(file, text), text, start, end) {
            Ok((span, line_text)) => self.sites.push(ProbeSite {
                file: file.clone(),
                place: place_as(span, line_text),
                class,
                origin: syntax::origin(),
            }),
            Err(reason) => self.unplaced(file, reason),
        }
    }
}

impl Code {
    /// Runs one probe over its scope, and says what its population shows.
    pub fn probe(&self, request: &Probe, stop: impl Fn() -> bool) -> ProbeOutcome {
        self.probe_of_the_keeper(request, &stop).unwrap_or_else(|| {
            super::settled(with_retries(|attempt| {
                self.judge_probe(request, attempt, &stop)
            }))
        })
    }

    /// The answer of the keeper to a probe that a language server or a kept module graph answers.
    /// The other probes read the text of their scope and gain nothing there.
    fn probe_of_the_keeper(&self, request: &Probe, stop: &dyn Fn() -> bool) -> Option<ProbeOutcome> {
        matches!(
            request.name,
            ProbeName::DeadCode | ProbeName::TestReach | ProbeName::Encapsulation | ProbeName::Coupling
        )
        .then_some(())?;
        self.kept(|| service::Question::Probe(request.clone()), stop)
    }

    fn judge_probe(&self, request: &Probe, attempt: Attempt, stop: &dyn Fn() -> bool) -> Result<ProbeOutcome, Ending> {
        let view = workspace::View::new(self.workspace.clone());
        let judged = match request.name {
            ProbeName::TypeSafety => self.judge_crossings(request.scope.as_ref(), stop)?,
            ProbeName::Encapsulation => self.judge_encapsulation(&view, request.scope.as_ref(), stop)?,
            ProbeName::Coupling => self.judge_coupling(request.scope.as_ref(), stop)?,
            ProbeName::DeadCode => return self.judge_dead_code(request.scope.as_ref(), attempt, stop),
            ProbeName::TestReach => self.judge_test_reach(&view, request.scope.as_ref(), stop)?,
            ProbeName::Injection => self.judge_injection(request.scope.as_ref())?,
            ProbeName::GeneratedFresh => self.judge_generated(request.scope.as_ref(), stop)?,
        };
        judged.answer(request.name, view, stop)
    }

    /// Reads the TypeScript and JavaScript files of the scope, and hands each to `each_file`. A
    /// Rust file is not judged by a TypeScript probe, and the answer names it as a limit.
    pub(crate) fn judge_typescript(
        &self,
        scope: Option<&WorkspacePath>,
        each_file: impl FnMut(&mut Judged, &WorkspacePath, &str),
    ) -> Result<Judged, Ending> {
        let (files, gaps) = workspace::sources(&self.workspace, scope)?;
        Ok(Judged::typescript(&files, gaps, each_file))
    }
}

impl Judged {
    pub(super) fn typescript(
        sources: &workspace::Sources,
        gaps: Vec<Gap>,
        mut each_file: impl FnMut(&mut Self, &WorkspacePath, &str),
    ) -> Self {
        let mut judged = Self::begin(
            sources
                .iter()
                .map(|(file, (_, text))| (file.clone(), blake3::hash(text.as_bytes())))
                .collect(),
            gaps.into_iter()
                .map(|gap| ProbeGap::Source { gap })
                .collect(),
        );
        for (file, (language, text)) in sources {
            if *language == Language::Rust {
                judged.limit(Limit::OtherLanguage);
                continue;
            }
            each_file(&mut judged, file, text);
        }
        judged
    }

    fn answer(mut self, name: ProbeName, view: workspace::View, stop: &dyn Fn() -> bool) -> Result<ProbeOutcome, Ending> {
        let snapshot = match name {
            ProbeName::GeneratedFresh => crate::conventions::generated::snapshot(view.root(), &self.read)?,
            ProbeName::TestReach | ProbeName::Encapsulation => {
                view.observe(std::mem::take(&mut self.read).into())?;
                view.close(stop)?.snapshot
            }
            _ => unchanged(view.root(), &self.read)?,
        };
        let coverage = u32::try_from(self.examined.len()).unwrap_or(u32::MAX);
        let answer = ProbeAnswer {
            name,
            examined: self.examined,
            sites: self.sites,
            basis: AnswerBasis { limits: self.limits, snapshot },
        };
        Ok(Outcome::settle(answer, coverage, self.gaps))
    }
}
