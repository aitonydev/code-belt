//! The text of `change batch`: a short answer with each file's lines, the verdict of the checks and
//! the receipt. `--json` gives every edit.

use code_contract::{BatchChange, BatchDone, BatchFile, BatchPlan, ChangeBatchOutcome, ChangeGap, Edit};

use ait_cli::count_noun as count;

use super::change::{applied_line, effected, gap_section, unsaid_gap_section};
use super::lines::line;

pub(crate) fn change_batch(outcome: &ChangeBatchOutcome) -> String {
    effected(outcome, planned, applied)
}

fn planned(plan: &BatchPlan, gaps: &[ChangeGap]) -> String {
    let mut text = String::new();
    // A plan with a gap left edits out.
    let (verdict, apply) = if gaps.is_empty() {
        ("planned:", "--apply")
    } else {
        ("incomplete: planned", "--apply --partial")
    };
    line(
        &mut text,
        &format!(
            "{verdict} {}; nothing was written, and {apply} applies it",
            sizes(&plan.change.edits, &plan.files)
        ),
    );
    file_lines(&mut text, &plan.files);
    gap_section(&mut text, gaps);
    trimmed(text)
}

fn applied(done: &BatchDone, gaps: &[ChangeGap]) -> String {
    let mut text = String::new();
    let what = sizes(&done.change.edits, &done.files);
    line(&mut text, &applied_line(&what, &done.change, gaps));
    file_lines(&mut text, &done.files);
    let receipt = &done.change.recovery.receipt;
    line(
        &mut text,
        &format!("receipt: {receipt}  (undo: code-belt change recover {receipt})"),
    );
    unsaid_gap_section(&mut text, gaps);
    trimmed(text)
}

/// The places written and the files: each replaced range is one edit, and so is each file that the
/// batch creates or deletes.
fn sizes(edits: &[Edit], files: &[BatchFile]) -> String {
    let whole = files
        .iter()
        .filter(|file| file.change != BatchChange::Edited)
        .count();
    format!(
        "{} in {}",
        count(edits.len() + whole, "edit"),
        count(files.len(), "file")
    )
}

fn file_lines(text: &mut String, files: &[BatchFile]) {
    for file in files {
        line(text, &format!("  {}", file_words(file)));
    }
}

fn file_words(file: &BatchFile) -> String {
    let lines = match file.change {
        BatchChange::Edited => format!("+{} -{}", file.added, file.removed),
        BatchChange::Created => format!("+{} (created)", file.added),
        BatchChange::Deleted => format!("-{} (deleted)", file.removed),
    };
    let unread = if file.compiled {
        ""
    } else {
        "  (no compiler reads it)"
    };
    format!("{}  {lines}{unread}", file.file)
}

fn trimmed(mut text: String) -> String {
    text.truncate(text.trim_end_matches('\n').len());
    text
}
