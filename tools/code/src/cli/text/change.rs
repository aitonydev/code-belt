//! The text of change operations shows the edits, file transitions, verification, receipt and gaps.

use ait_core::{Effected, Outcome};
use code_contract::{
    ChangeApplyOutcome, ChangeDone, ChangeGap, ChangeIntent, ChangePlan, ChangeRecoverOutcome, ChangeRenameOutcome, FileChange,
    Recovered, Refusal, Selector, Verification,
};

use ait_cli::count_noun as count;

use super::edits::{edit_lines, files_line, mention_lines};
use super::lines::{line, section, without_answer};

/// The text of one change that plans or applies edits, for `change rename`, `change delete`,
/// `change action` and `change imports`: whether it was planned or applied, then each edit.
pub(crate) fn change_effect(outcome: &ChangeRenameOutcome) -> String {
    effected(outcome, planned, applied)
}

/// The text of an outcome that plans or applies: the side that it holds, with its gaps.
pub(super) fn effected<P, D>(
    outcome: &Outcome<Effected<P, D>, ChangeGap, Refusal>,
    planned: fn(&P, &[ChangeGap]) -> String,
    applied: fn(&D, &[ChangeGap]) -> String,
) -> String {
    match outcome {
        Outcome::Answered { value: Effected::Planned { plan }, .. } => planned(plan, &[]),
        Outcome::Answered { value: Effected::Applied { done }, .. } => applied(done, &[]),
        Outcome::Incomplete { value: Effected::Planned { plan }, coverage } => planned(plan, coverage.gaps()),
        Outcome::Incomplete { value: Effected::Applied { done }, coverage } => applied(done, coverage.gaps()),
        Outcome::Refused { .. } | Outcome::Unavailable { .. } | Outcome::Cancelled {} => without_answer(outcome),
    }
}

/// The first line of an applied change: its state, what it wrote and the verdict of its checks.
pub(super) fn applied_line(what: &str, done: &ChangeDone, gaps: &[ChangeGap]) -> String {
    let state = if gaps.is_empty() {
        "applied"
    } else {
        "incomplete"
    };
    format!(
        "{state}: {what}, {}",
        verification_words(&done.verification)
    )
}

/// The text of one `change apply`: the applied change, with every gap that keeps it incomplete.
pub(crate) fn change_apply(outcome: &ChangeApplyOutcome) -> String {
    match outcome {
        Outcome::Answered { value, .. } => applied(value, &[]),
        Outcome::Incomplete { value, coverage } => applied(value, coverage.gaps()),
        Outcome::Refused { .. } | Outcome::Unavailable { .. } | Outcome::Cancelled {} => without_answer(outcome),
    }
}

/// The text of one `change recover`: the receipt restored, the paths restored, and
/// the files that already held their earlier bytes.
pub(crate) fn change_recover(outcome: &ChangeRecoverOutcome) -> String {
    match outcome {
        Outcome::Answered { value, .. } => recovered(value, &[]),
        Outcome::Incomplete { value, coverage } => recovered(value, coverage.gaps()),
        Outcome::Refused { .. } | Outcome::Unavailable { .. } | Outcome::Cancelled {} => without_answer(outcome),
    }
}

fn recovered(done: &Recovered, gaps: &[ChangeGap]) -> String {
    let mut text = String::new();
    let state = if gaps.is_empty() {
        "recovered"
    } else {
        "incomplete"
    };
    line(
        &mut text,
        &format!(
            "{state}: receipt {}, {} restored, {} already as before",
            done.receipt,
            count(done.restored.len(), "file"),
            count(done.skipped.len(), "file"),
        ),
    );
    files_line(&mut text, "restored", &done.restored);
    files_line(&mut text, "already as before", &done.skipped);
    gap_section(&mut text, gaps);
    text.truncate(text.trim_end_matches('\n').len());
    text
}

/// What a plan without a gap says when it holds no edit and moves no file.
pub(super) fn nothing_to_change(plan: &ChangePlan, gaps: &[ChangeGap]) -> Option<String> {
    let empty = plan.edits.is_empty() && plan.file_changes.is_empty() && gaps.is_empty();
    let files: Vec<&str> = plan
        .files
        .iter()
        .map(|planned| planned.file.as_str())
        .collect();
    empty.then(|| {
        format!(
            "nothing to change: {} already holds the result, so nothing was written",
            files.join(", ")
        )
    })
}

pub(super) fn planned(plan: &ChangePlan, gaps: &[ChangeGap]) -> String {
    if let Some(text) = nothing_to_change(plan, gaps) {
        return text;
    }
    let mut text = String::new();
    let edits = count(plan.edits.len(), "edit");
    let what = match &plan.intent {
        Some(ChangeIntent::Move { from, to, .. }) => format!("move {from} to {to}, {edits}"),
        Some(ChangeIntent::Delete { target: Selector::File { file }, .. }) => format!("delete {file}"),
        _ => edits,
    };
    let next = next_step(plan, gaps.is_empty());
    line(
        &mut text,
        &format!("planned: {what}; nothing was written, and {next}"),
    );
    edit_lines(&mut text, &plan.edits);
    rewrite_counts(&mut text, &plan.rewrite_counts);
    not_followed(&mut text, &plan.not_followed);
    mention_lines(&mut text, plan.mentions.as_ref());
    file_change_lines(&mut text, &plan.file_changes);
    line(
        &mut text,
        &format!("provider: {} {}", plan.provider.name, plan.provider.version),
    );
    gap_section(&mut text, gaps);
    text.truncate(text.trim_end_matches('\n').len());
    text
}

const fn next_step(plan: &ChangePlan, complete: bool) -> &'static str {
    match (complete, accepts_gaps(plan)) {
        (true, _) => "--apply applies it",
        (false, Some(true)) => "--apply applies it with the gaps below",
        (false, Some(false)) => "--apply writes nothing while a gap below remains; read each place, then add --accept-gaps",
        (false, None) => "--apply writes nothing while a gap below remains",
    }
}

/// Whether the plan accepts its gaps. Nothing, for a change that cannot.
const fn accepts_gaps(plan: &ChangePlan) -> Option<bool> {
    match &plan.intent {
        Some(
            ChangeIntent::Move { accept_gaps, .. }
            | ChangeIntent::Rename { accept_gaps, .. }
            | ChangeIntent::Delete { accept_gaps, .. },
        ) => Some(*accept_gaps),
        _ => None,
    }
}

pub(super) fn applied(done: &ChangeDone, gaps: &[ChangeGap]) -> String {
    let mut text = String::new();
    let what = if done.edits.is_empty() {
        count(done.applied.len(), "file")
    } else {
        count(done.edits.len(), "edit")
    };
    line(&mut text, &applied_line(&what, done, gaps));
    edit_lines(&mut text, &done.edits);
    rewrite_counts(&mut text, &done.rewrite_counts);
    not_followed(&mut text, &done.not_followed);
    mention_lines(&mut text, done.mentions.as_ref());
    files_line(&mut text, "changed files", &done.applied);
    files_line(&mut text, "not changed", &done.unresolved);
    let receipt = &done.recovery.receipt;
    let undo = if gaps.is_empty() {
        String::new()
    } else {
        format!("  (undo: code-belt change recover {receipt})")
    };
    line(&mut text, &format!("receipt: {receipt}{undo}"));
    line(
        &mut text,
        &format!("provider: {} {}", done.provider.name, done.provider.version),
    );
    unsaid_gap_section(&mut text, gaps);
    text.truncate(text.trim_end_matches('\n').len());
    text
}

fn rewrite_counts(text: &mut String, counts: &[code_contract::RewriteCount]) {
    for row in counts {
        line(
            text,
            &format!(
                "rule {}: {} in {}",
                row.rule,
                count(
                    usize::try_from(row.replacements).unwrap_or(usize::MAX),
                    "replacement"
                ),
                count(row.files.len(), "file")
            ),
        );
    }
}

/// The module names that no static reading follows, which the caller checks when a file they load
/// could be the moved one.
fn not_followed(text: &mut String, names: &[code_contract::Gap]) {
    for gap in names {
        if let code_contract::Gap::UnresolvedImport { file, at, .. } = gap {
            let places: Vec<String> = at.iter().map(ToString::to_string).collect();
            line(
                text,
                &format!(
                    "not followed: {file} computes a module name when it runs, at {}",
                    places.join(", ")
                ),
            );
        }
    }
}

fn file_change_lines(text: &mut String, changes: &[FileChange]) {
    for change in changes {
        match change {
            FileChange::Create { file, mode, .. } => line(
                text,
                &format!("file: create {file} with mode {:o}", mode.bits()),
            ),
            FileChange::Delete { file } => line(text, &format!("file: delete {file}")),
            FileChange::Rename { from, to } => line(text, &format!("file: rename {from} to {to}")),
        }
    }
}

pub(super) fn verification_words(verification: &Verification) -> String {
    match verification {
        Verification::Passed { by, existing: None } => format!("verified by `{by}`"),
        Verification::Passed { by, existing: Some(existing) } => {
            format!("no new error from `{by}`, which is not a pass: {existing}")
        }
        Verification::Failed { by, .. } => {
            format!("NOT verified: `{by}` failed, and the file transitions stay in place")
        }
        Verification::Stale { by } => format!("NOT verified: files changed around `{by}`"),
        Verification::NotRun { reason } => format!("NOT verified: {reason}"),
    }
}

pub(super) fn gap_section(text: &mut String, gaps: &[ChangeGap]) {
    section(text, "gaps:", gaps.iter().map(|gap| format!("  {gap}")));
}

/// The gaps of an applied change that its first line has not said: that line says why a check
/// did not run.
pub(super) fn unsaid_gap_section(text: &mut String, gaps: &[ChangeGap]) {
    let unsaid = gaps
        .iter()
        .filter(|gap| !matches!(gap, ChangeGap::VerificationNotRun { .. }));
    section(text, "gaps:", unsaid.map(|gap| format!("  {gap}")));
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroU32;

    use super::planned;
    use code_contract::{ChangeGap, ChangePlan, Edit, PlannedFile, Position, Provider, Span, WorkspacePath};

    #[test]
    fn a_multi_line_edit_names_the_line_where_it_ends() {
        let file = WorkspacePath::parse("src/lib.ts").expect("a path");
        let at = |line: u32, column: u32| Position {
            line: NonZeroU32::new(line).expect("a line"),
            column: NonZeroU32::new(column).expect("a column"),
        };
        let span = Span::new(file.clone(), at(9, 1), at(11, 2)).expect("a span");
        let plan = ChangePlan {
            rewrite_counts: Vec::new(),
            not_followed: Vec::new(),
            mentions: None,
            edits: vec![Edit { span: span.into(), new_text: String::new() }],
            file_changes: Vec::new(),
            files: vec![PlannedFile { file, digest: "00".to_owned() }],
            snapshot: "snapshot".to_owned(),
            provider: Provider { name: "oxc".to_owned(), version: "0.165.1".to_owned() },
            intent: None,
        };
        let output = planned(&plan, &[]);
        assert!(output.contains("9:1–11:2"), "{output}");
        assert!(output.contains("and --apply applies it"), "{output}");
        let gap = ChangeGap::VerificationNotRun { reason: "a reason".to_owned() };
        let stopped = planned(&plan, &[gap]);
        assert!(
            stopped.contains("--apply writes nothing while a gap below remains"),
            "{stopped}"
        );
    }

    #[test]
    fn a_file_delete_plan_names_the_path_and_says_nothing_was_written() {
        // Older stored plans omit rewriteCounts; decoding must preserve their text presentation.
        let plan: ChangePlan = serde_json::from_value(serde_json::json!({
            "edits": [], "fileChanges": [{"kind": "delete", "file": "src/orphan.ts"}],
            "files": [{"file": "src/orphan.ts", "digest": "00"}], "snapshot": "snapshot",
            "provider": {"name": "oxc", "version": "0.165.1"},
            "intent": {"kind": "delete", "target": {"kind": "file", "file": "src/orphan.ts"}}
        }))
        .expect("an older plan without rewrite counts");
        assert_eq!(plan.rewrite_counts, []);
        let output = planned(&plan, &[]);
        assert!(output.contains("planned: delete src/orphan.ts"), "{output}");
        assert!(output.contains("file: delete src/orphan.ts"), "{output}");
        assert!(output.contains("nothing was written"), "{output}");
    }
}
