//! The dead-code probe presents the live unused judgment and its convention evidence as sites.

use std::path::Path;

use ait_core::Outcome;
use code_contract::{
    AnswerBasis, EvidenceSource, FrameworkUse, Origin, ProbeAnswer, ProbeClass, ProbeGap, ProbeName, ProbeOutcome, ProbeSite,
    Provider, SitePlace, UnusedAnswer, UnusedDeclaration, WorkspacePath,
};

use super::Ending;
use super::ending::Attempt;
use crate::Code;
use crate::provider::Language;

impl Code {
    pub(super) fn judge_dead_code(
        &self,
        scope: Option<&WorkspacePath>,
        attempt: Attempt,
        stop: &dyn Fn() -> bool,
    ) -> Result<ProbeOutcome, Ending> {
        let (files, judging) = self.judge_unused(scope, attempt, stop)?;
        let providers = judging.providers.clone();
        let outcome = judging.answer(&files);
        let examined = files.into_keys().collect();
        let (value, mut gaps) = match outcome {
            Outcome::Answered { value, .. } => (value, Vec::new()),
            Outcome::Incomplete { value, coverage } => (
                value,
                coverage
                    .gaps()
                    .iter()
                    .cloned()
                    .map(|gap| ProbeGap::Source { gap })
                    .collect(),
            ),
            Outcome::Refused { refusal } => return Err(Ending::Refused(refusal)),
            Outcome::Unavailable { missing } => return Err(Ending::Unavailable(missing)),
            Outcome::Cancelled {} => return Err(Ending::Cancelled),
        };
        let value = project(value, examined, &providers, &mut gaps);
        let population = u32::try_from(value.examined.len()).unwrap_or(u32::MAX);
        Ok(Outcome::settle(value, population, gaps))
    }
}

fn project(
    answer: UnusedAnswer,
    examined: Vec<WorkspacePath>,
    providers: &[(Language, Provider)],
    gaps: &mut Vec<ProbeGap>,
) -> ProbeAnswer {
    let mut sites: Vec<_> = answer
        .framework_uses
        .into_iter()
        .map(convention_site)
        .collect();
    sites.extend(answer.unused_files.into_iter().map(|file| ProbeSite {
        file: file.file,
        origin: file.origin,
        place: SitePlace::Module {},
        class: ProbeClass::UnusedFile {},
    }));
    for unused in answer.unused {
        match unused_site(unused, providers) {
            Ok(site) => sites.push(site),
            Err(gap) => gaps.push(gap),
        }
    }
    sites.sort_by(|left, right| left.file.cmp(&right.file));
    ProbeAnswer {
        name: ProbeName::DeadCode,
        examined,
        sites,
        basis: AnswerBasis { limits: answer.limits, snapshot: answer.snapshot },
    }
}

fn convention_site(used: FrameworkUse) -> ProbeSite {
    ProbeSite {
        file: used.file,
        place: SitePlace::Module {},
        class: ProbeClass::FrameworkUse { framework: used.framework },
        origin: used.origin,
    }
}

fn unused_site(unused: UnusedDeclaration, providers: &[(Language, Provider)]) -> Result<ProbeSite, ProbeGap> {
    let file = unused.declaration.span.file().clone();
    let language = Language::of(Path::new(file.as_str()));
    let Some((_, provider)) = providers
        .iter()
        .find(|(supported, _)| Some(*supported) == language)
    else {
        return Err(ProbeGap::Unclassified {
            at: vec![unused.declaration.span.start()],
            file,
            reason: "the live unused judgment has no provider identity for this language".to_owned(),
        });
    };
    Ok(ProbeSite {
        file,
        place: SitePlace::Declaration { span: unused.declaration.span, line_text: unused.declaration.line_text },
        class: ProbeClass::UnusedDeclaration { name: unused.name },
        origin: Origin { source: EvidenceSource::LanguageProvider, program: provider.clone() },
    })
}
