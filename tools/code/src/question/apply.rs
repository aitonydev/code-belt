//! `change apply`: a plan that `change rename` computed, admitted again and committed through the
//! change owner. A plan whose files changed since it was read is refused, and nothing is written.

use ait_core::{Effected, Outcome};
use code_contract::{
    ChangeAction, ChangeApply, ChangeApplyOutcome, ChangeBatch, ChangeDelete, ChangeDone, ChangeGap, ChangeImports,
    ChangeIntent, ChangeMove, ChangePlan, ChangeRename, ChangeRenameOutcome, ChangeReplace, ChangeRewrite, ChangeRewriteFile,
    Refusal, Span, WorkspacePath,
};

use crate::{Code, change};

use super::{Ending, settled};

impl Code {
    /// Applies a plan: admits it, refuses it when any of its files changed since it was read, and
    /// otherwise writes the edits, verifies them and keeps the receipt of the replaced bytes.
    ///
    /// The writer keeps a conflicting save that reached the target before the exchange. An
    /// already-open handle can still write to the displaced inode after it has been checked.
    pub(crate) fn change_apply(&self, request: &ChangeApply, stop: impl Fn() -> bool) -> ChangeApplyOutcome {
        settled(
            self.apply(request, &stop)
                .map(|settled| Outcome::settle(settled.done, settled.population, settled.gaps)),
        )
    }

    pub(super) fn apply(&self, request: &ChangeApply, stop: &dyn Fn() -> bool) -> Result<change::Settled, Ending> {
        if let Some(ChangeIntent::Rewrite { pattern, .. }) = &request.plan.intent
            && crate::pattern::uses_declaration_modules(pattern)
        {
            return Err(change::semantic_rewrite_refusal().into());
        }
        let receipts = change::Receipts::from_env()?;
        let mut accepted = Vec::new();
        let mut settled = change::commit(&self.workspace, &request.plan, &receipts, stop, || {
            let current = self.current_plan(&request.plan, &mut accepted, stop)?;
            // A mention is no part of the change, so a document that was saved since the preview does
            // not refuse it.
            let current = ChangePlan { mentions: request.plan.mentions.clone(), ..current };
            if current == request.plan {
                Ok(())
            } else {
                Err(change::malformed("the current edits differ from the submitted plan").into())
            }
        })?;
        settled.gaps.extend(accepted);
        Ok(settled)
    }

    /// What a submitted plan names, planned again. The gaps that the plan accepts go to `accepted`; any
    /// other gap refuses it.
    fn current_plan(
        &self,
        submitted: &ChangePlan,
        accepted: &mut Vec<ChangeGap>,
        stop: &dyn Fn() -> bool,
    ) -> Result<ChangePlan, Ending> {
        let intent = submitted.intent.clone().ok_or_else(|| {
            Ending::from(change::malformed(
                "the plan has no intent; preview the change again",
            ))
        })?;
        match intent {
            ChangeIntent::Move { from, to, accept_gaps } => {
                let request = ChangeMove { from, to, apply: false, accept_gaps };
                accepted_plan(self.change_move(&request, stop), accept_gaps, accepted)
            }
            ChangeIntent::Rename { target, new_name, accept_gaps } => {
                let request = ChangeRename { target, new_name, apply: false, accept_gaps };
                accepted_plan(self.change_rename(&request, stop), accept_gaps, accepted)
            }
            ChangeIntent::Action { span, action } => self.current_action_plan(span, action, stop),
            ChangeIntent::Imports { file } => self.current_imports_plan(file, stop),
            ChangeIntent::Replace { target, text } => {
                let request = ChangeReplace { target, text, apply: false };
                complete_plan(self.change_replace(&request, stop)).map(|plan| plan.change)
            }
            ChangeIntent::Batch { edits } => {
                let request = ChangeBatch { edits, apply: false, partial: false };
                complete_plan(self.change_batch(&request, stop)).map(|plan| plan.change)
            }
            ChangeIntent::Delete { target, accept_gaps } => {
                let request = ChangeDelete { target, apply: false, accept_gaps };
                accepted_plan(self.change_delete(&request, stop), accept_gaps, accepted)
            }
            ChangeIntent::Rewrite { pattern, replacement, scope, rules, settle } => {
                let request = ChangeRewrite { pattern, replacement, scope, apply: false, rules, settle };
                complete_plan(self.change_rewrite(&request, stop))
            }
            ChangeIntent::RewriteFile { file, scope, settle } => complete_plan(self.change_rewrite_file(
                &ChangeRewriteFile { file, scope, apply: false, settle },
                stop,
            )),
        }
    }

    /// The provider action that a stored plan names, planned again without writing.
    fn current_action_plan(&self, span: Span, action: String, stop: &dyn Fn() -> bool) -> Result<ChangePlan, Ending> {
        let request = ChangeAction { span, action, apply: false };
        complete_plan(self.change_action(&request, stop))
    }

    /// The organized imports that a stored plan names, planned again without writing.
    fn current_imports_plan(&self, file: WorkspacePath, stop: &dyn Fn() -> bool) -> Result<ChangePlan, Ending> {
        let request = ChangeImports { file, apply: false };
        complete_plan(self.change_imports(&request, stop))
    }
}

fn incomplete_plan() -> Ending {
    change::malformed("the current preview is incomplete; inspect its evidence gaps").into()
}

/// The plan of a rename that was only planned, with its gaps.
pub(super) fn planned(outcome: ChangeRenameOutcome) -> Result<(ChangePlan, Vec<ChangeGap>), Ending> {
    match outcome {
        Outcome::Incomplete { value: Effected::Planned { plan }, coverage } => Ok((plan, coverage.gaps().to_vec())),
        outcome => complete_plan(outcome).map(|plan| (plan, Vec::new())),
    }
}

/// The plan of an outcome whose gaps are accepted, which go to `accepted`.
fn accepted_plan(
    outcome: Outcome<Effected<ChangePlan, ChangeDone>, ChangeGap, Refusal>,
    accept_gaps: bool,
    accepted: &mut Vec<ChangeGap>,
) -> Result<ChangePlan, Ending> {
    match outcome {
        Outcome::Incomplete { value: Effected::Planned { plan }, coverage } if accept_gaps => {
            accepted.extend_from_slice(coverage.gaps());
            Ok(plan)
        }
        outcome => complete_plan(outcome),
    }
}

fn complete_plan<P, D>(outcome: Outcome<Effected<P, D>, ChangeGap, Refusal>) -> Result<P, Ending> {
    match outcome {
        Outcome::Answered { value: Effected::Planned { plan }, .. } => Ok(plan),
        Outcome::Answered { value: Effected::Applied { .. }, .. } | Outcome::Incomplete { .. } => Err(incomplete_plan()),
        Outcome::Refused { refusal } => Err(refusal.into()),
        Outcome::Unavailable { missing } => Err(Ending::Unavailable(missing)),
        Outcome::Cancelled {} => Err(Ending::Cancelled),
    }
}
