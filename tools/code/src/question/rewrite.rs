//! `change rewrite`: the plan of every match of a pattern rewritten by a template, or with `apply` the
//! plan committed through the change owner, which writes it and verifies it.

use ait_core::{Effected, Outcome};
use code_contract::{
    ChangeDone, ChangeGap, ChangeIntent, ChangePlan, ChangeRefusal, ChangeRewrite, ChangeRewriteOutcome, MatchRefusal,
    PatternError, PlannedFile, Refusal, RewriteRule,
};

use crate::pattern::{self, MatchEnding};
use crate::{Code, change, workspace};

use super::{Ending, settled, unchanged};

/// A rewrite that settled: its effect, its gaps, and how many files its search covered.
pub(super) type Rewritten = (Effected<ChangePlan, ChangeDone>, Vec<ChangeGap>, u32);

/// A plan of a rewrite with its gaps and the number of files its search covered.
pub(super) type Planned = (ChangePlan, Vec<ChangeGap>, u32);

impl Code {
    /// Rewrites every match of a pattern by a template: the plan of the edits, or with `apply` the plan
    /// committed by the change owner. A gap of the search, or a match that the template cannot be
    /// written for, keeps the outcome incomplete.
    pub(crate) fn change_rewrite(&self, request: &ChangeRewrite, stop: impl Fn() -> bool) -> ChangeRewriteOutcome {
        settled(
            self.rewrite(request, &stop)
                .map(|(effected, gaps, population)| Outcome::settle(effected, population, gaps)),
        )
    }

    fn rewrite(&self, request: &ChangeRewrite, stop: &dyn Fn() -> bool) -> Result<Rewritten, Ending> {
        let (planned, covered) = if request.settled() {
            let planned = self.settled_plan(request, stop)?;
            let covered = planned.1.is_empty();
            (planned, covered)
        } else {
            self.single_plan(request, stop)?
        };
        self.finish_rewrite(planned, request.apply && covered, stop)
    }

    pub(super) fn finish_rewrite(
        &self,
        (plan, mut gaps, population): Planned,
        apply: bool,
        stop: &dyn Fn() -> bool,
    ) -> Result<Rewritten, Ending> {
        if !apply || plan.edits.is_empty() {
            return Ok((Effected::Planned { plan }, gaps, population));
        }
        let settled = self.commit(&plan, stop)?;
        gaps.extend(settled.gaps);
        Ok((Effected::Applied { done: settled.done }, gaps, population))
    }

    /// The plan of one rule, written once: two matches that overlap are refused.
    fn single_plan(&self, request: &ChangeRewrite, stop: &dyn Fn() -> bool) -> Result<(Planned, bool), Ending> {
        (!request.apply || !pattern::uses_declaration_modules(&request.pattern))
            .then_some(())
            .ok_or_else(change::semantic_rewrite_refusal)?;
        let template = RewriteRule::new(request.pattern.clone(), request.replacement.clone()).map_err(template_refusal)?;
        let admitted = pattern::admit_matches(self, &request.pattern, request.scope.as_ref(), stop).map_err(search_ending)?;
        let rewrite = change::plan_rewrite(request.pattern.language(), &admitted, &template, |file| {
            workspace::target_text(&self.workspace, file)
        })?;
        let gaps: Vec<ChangeGap> = admitted
            .gaps()
            .iter()
            .chain(&rewrite.gaps)
            .cloned()
            .map(|gap| ChangeGap::Search { gap })
            .collect();
        let population = u32::try_from(admitted.population()).unwrap_or(u32::MAX);
        let snapshot = match admitted.resolution() {
            Some(inputs) => workspace::snapshot_name(inputs),
            None => unchanged(&self.workspace, &rewrite.digests)?,
        };
        let count = code_contract::RewriteCount {
            rule: 0,
            replacements: u32::try_from(rewrite.edits.len()).unwrap_or(u32::MAX),
            files: rewrite.digests.keys().cloned().collect(),
        };
        let mut plan = Self::plan_of(intent(request), rewrite.edits, &rewrite.digests, snapshot);
        plan.rewrite_counts = vec![count];
        // A fully examined match may lack an optional capture. Leave only that match alone.
        // Unread candidates and blocks outside the pattern hold the entire write.
        let covered = admitted.gaps().is_empty()
            && !admitted
                .matches()
                .iter()
                .any(pattern::AdmittedMatch::unmatched_ruby_block);
        Ok(((plan, gaps, population), covered))
    }

    /// The plan, with the intent that replans it.
    pub(super) fn plan_of(
        intent: ChangeIntent,
        edits: Vec<code_contract::Edit>,
        digests: &std::collections::BTreeMap<code_contract::WorkspacePath, blake3::Hash>,
        snapshot: String,
    ) -> ChangePlan {
        ChangePlan {
            rewrite_counts: Vec::new(),
            not_followed: Vec::new(),
            mentions: None,
            edits,
            file_changes: Vec::new(),
            files: digests
                .iter()
                .map(|(file, digest)| PlannedFile { file: file.clone(), digest: digest.to_hex().to_string() })
                .collect(),
            snapshot,
            provider: pattern::origin().program,
            intent: Some(intent),
        }
    }
}

pub(super) fn intent(request: &ChangeRewrite) -> ChangeIntent {
    ChangeIntent::Rewrite {
        pattern: request.pattern.clone(),
        replacement: request.replacement.clone(),
        scope: request.scope.clone(),
        rules: request.rules.clone(),
        settle: request.settle,
    }
}

/// The template names a capture that the pattern does not capture, or the pattern is not admitted.
pub(super) fn template_refusal(error: PatternError) -> Ending {
    let why = match error {
        PatternError::ReplacementUsesUncaptured { capture } => ChangeRefusal::RewriteUnknownCapture { capture },
        other => ChangeRefusal::PatternNotAdmitted { reason: other.to_string() },
    };
    change::refused(why).into()
}

/// The ending of a search that could not start: the pattern, the scope or the workspace is refused,
/// or the caller stopped it.
pub(super) fn search_ending(ending: MatchEnding) -> Ending {
    match ending {
        MatchEnding::Cancelled => Ending::Cancelled,
        MatchEnding::Refused(MatchRefusal::InvalidPattern { reason }) => {
            change::refused(ChangeRefusal::PatternNotAdmitted { reason }).into()
        }
        MatchEnding::Refused(MatchRefusal::WorkspaceNotRead { reason }) => Refusal::WorkspaceNotRead { reason }.into(),
        MatchEnding::Refused(MatchRefusal::ScopeNotRead { scope, reason }) => {
            Refusal::TargetFileNotRead { file: scope, reason }.into()
        }
    }
}
