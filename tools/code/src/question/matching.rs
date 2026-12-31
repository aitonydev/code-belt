//! `match`: where a structural pattern occurs, over every file of its language in scope. The
//! matches come from the admission of the pattern, and the answer lists each file it searched.

use std::collections::BTreeMap;

use ait_core::Outcome;
use code_contract::{Capture, Match, MatchAnswer, MatchLimit, MatchOutcome, Matched, WorkspacePath};

use crate::pattern::{self, AdmittedMatches, MatchEnding};
use crate::{Code, workspace};

impl Code {
    /// Where a structural pattern occurs. Each file of the pattern's language in the scope is
    /// parsed; a file that cannot be parsed, or a required capture that cannot be resolved, is a
    /// gap, and the answer is then incomplete.
    pub(crate) fn match_pattern(&self, request: &Match, stop: impl Fn() -> bool) -> MatchOutcome {
        settle_match(self.match_answer(request, &stop))
    }

    fn match_answer(&self, request: &Match, stop: &dyn Fn() -> bool) -> Result<MatchOutcome, MatchEnding> {
        let admitted = pattern::admit_matches(self, &request.pattern, request.scope.as_ref(), stop)?;
        let population = u32::try_from(admitted.population()).unwrap_or(u32::MAX);
        let gaps = admitted.gaps().to_vec();
        Ok(Outcome::settle(answer_of(&admitted), population, gaps))
    }
}

fn answer_of(admitted: &AdmittedMatches) -> MatchAnswer {
    let digests: BTreeMap<WorkspacePath, blake3::Hash> = admitted
        .files()
        .map(|(file, digest)| (file.clone(), *digest))
        .collect();
    MatchAnswer {
        matches: admitted.matches().iter().map(matched).collect(),
        searched: digests.keys().cloned().collect(),
        origin: pattern::origin(),
        limits: if admitted.resolution().is_some() {
            vec![MatchLimit::SyntaxOnly {}]
        } else {
            vec![
                MatchLimit::SyntaxOnly {},
                MatchLimit::ResolutionFromImportsOnly {},
            ]
        },
        snapshot: workspace::snapshot_name(admitted.resolution().unwrap_or(&digests)),
    }
}

fn matched(found: &pattern::AdmittedMatch) -> Matched {
    Matched {
        span: found.span().clone(),
        line: found.line().clone(),
        captures: found
            .captures()
            .iter()
            .map(|capture| Capture {
                name: capture.name().clone(),
                span: capture.span().clone(),
                text: capture.text().to_owned(),
                module: capture.module().cloned(),
            })
            .collect(),
    }
}

fn settle_match(result: Result<MatchOutcome, MatchEnding>) -> MatchOutcome {
    match result {
        Ok(outcome) => outcome,
        Err(MatchEnding::Refused(refusal)) => Outcome::Refused { refusal },
        Err(MatchEnding::Cancelled) => Outcome::Cancelled {},
    }
}
