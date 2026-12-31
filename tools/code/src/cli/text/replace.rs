//! The text of `change replace`: the span that the replacement removes and the span that the new
//! text takes, then the change as `change apply` prints it. The new text itself is not printed, so
//! a multi-line declaration cannot break the lines of the answer.

use ait_core::{Effected, Outcome};
use code_contract::{ChangeGap, ChangeReplaceOutcome, ReplaceDone, ReplacePlan, Replacement};

use super::change::{gap_section, nothing_to_change, verification_words};
use super::edits::files_line;
use super::lines::{line, without_answer};

/// The text of one `change replace`: planned or applied, with every gap that keeps it incomplete.
pub(crate) fn change_replace(outcome: &ChangeReplaceOutcome) -> String {
    match outcome {
        Outcome::Answered { value, .. } => replace_text(value, &[]),
        Outcome::Incomplete { value, coverage } => replace_text(value, coverage.gaps()),
        Outcome::Refused { .. } | Outcome::Unavailable { .. } | Outcome::Cancelled {} => without_answer(outcome),
    }
}

fn replace_text(value: &Effected<ReplacePlan, ReplaceDone>, gaps: &[ChangeGap]) -> String {
    match value {
        Effected::Planned { plan } => planned(plan, gaps),
        Effected::Applied { done } => applied(done, gaps),
    }
}

fn planned(plan: &ReplacePlan, gaps: &[ChangeGap]) -> String {
    if let Some(text) = nothing_to_change(&plan.change, gaps) {
        return text;
    }
    let mut text = String::new();
    line(
        &mut text,
        &format!(
            "planned: {}; nothing was written, and --apply writes it",
            replaced_words(&plan.replacement)
        ),
    );
    line(
        &mut text,
        &format!(
            "provider: {} {}",
            plan.change.provider.name, plan.change.provider.version
        ),
    );
    gap_section(&mut text, gaps);
    text.truncate(text.trim_end_matches('\n').len());
    text
}

fn applied(done: &ReplaceDone, gaps: &[ChangeGap]) -> String {
    let state = if gaps.is_empty() {
        "applied"
    } else {
        "incomplete"
    };
    let mut text = String::new();
    line(
        &mut text,
        &format!(
            "{state}: {}, {}",
            replaced_words(&done.replacement),
            verification_words(&done.change.verification)
        ),
    );
    files_line(&mut text, "written", &done.change.applied);
    files_line(&mut text, "not written", &done.change.unresolved);
    line(
        &mut text,
        &format!("receipt: {}", done.change.recovery.receipt),
    );
    line(
        &mut text,
        &format!(
            "provider: {} {}",
            done.change.provider.name, done.change.provider.version
        ),
    );
    gap_section(&mut text, gaps);
    text.truncate(text.trim_end_matches('\n').len());
    text
}

/// The span that the replacement removes, and the span that the new text takes.
fn replaced_words(replacement: &Replacement) -> String {
    format!("{} replaced by {}", replacement.old, replacement.new)
}
