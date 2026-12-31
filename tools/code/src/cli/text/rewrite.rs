//! The text of `change rewrite`: the edits of the plan, or of the applied change, as `change rename`
//! and `change replace` print them, with every gap that keeps the change incomplete.

use ait_core::{Effected, Outcome};
use code_contract::{ChangeDone, ChangeGap, ChangePlan, ChangeRewriteOutcome};

use super::change::{applied, planned};
use super::lines::without_answer;

/// The text of one `change rewrite`: planned or applied, with every gap that keeps it incomplete.
pub(crate) fn change_rewrite(outcome: &ChangeRewriteOutcome) -> String {
    match outcome {
        Outcome::Answered { value, .. } => rewrite_text(value, &[]),
        Outcome::Incomplete { value, coverage } => rewrite_text(value, coverage.gaps()),
        Outcome::Refused { .. } | Outcome::Unavailable { .. } | Outcome::Cancelled {} => without_answer(outcome),
    }
}

fn rewrite_text(value: &Effected<ChangePlan, ChangeDone>, gaps: &[ChangeGap]) -> String {
    match value {
        Effected::Planned { plan } => planned(plan, gaps),
        Effected::Applied { done } => applied(done, gaps),
    }
}
