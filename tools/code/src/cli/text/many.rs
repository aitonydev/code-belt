//! The text of `can-delete` for several targets: one line for each, in the order of the request, and
//! the words of a request that ended without answers. A caller that weighs a list wants the
//! verdicts, so a "no" names its first reference and leaves the others to `refs`.

use std::fmt::Write;

use ait_core::Outcome;
use code_contract::{CanDeleteEntry, CanDeleteOutcome, CanDeleteRefusal, MAX_TARGETS, RefsAnswer, RefsValue, Selector};

use super::evidence::{file_verdict, with_coverage};
use super::lines::gap_lines;
use super::verdict::verdict;

const MORE: &str = "all references of one: code-belt refs PATH#NAME";

/// The text of one `can-delete` of several targets.
pub(crate) fn can_delete_many(outcome: &CanDeleteOutcome) -> String {
    match outcome {
        Outcome::Answered { value, .. } | Outcome::Incomplete { value, .. } => value
            .entries
            .iter()
            .map(entry)
            .chain([MORE.to_owned()])
            .collect::<Vec<_>>()
            .join("\n"),
        Outcome::Refused { refusal } => format!("refused: {}", refusal_words(refusal)),
        Outcome::Unavailable { missing } => missing.to_string(),
        Outcome::Cancelled {} => "cancelled: the question was stopped before it ended".to_owned(),
    }
}

fn entry(entry: &CanDeleteEntry) -> String {
    let said = with_coverage(
        &entry.outcome,
        |value, gaps, kind, population| match value {
            RefsValue::Symbol(answer) => {
                let mut text = verdict(answer, gaps);
                text.push_str(&first_reference(answer));
                // A no needs no judgement: its gaps could only add to the references.
                if answer.nothing_depends_on_the_symbol() && !gaps.is_empty() {
                    text.push('\n');
                    gap_lines(&mut text, gaps);
                }
                text
            }
            RefsValue::File(answer) => file_verdict(answer, gaps, kind, population),
        },
    );
    format!(
        "{}\n  {}",
        named(&entry.target),
        said.trim_end().replace('\n', "\n  ")
    )
}

fn first_reference(answer: &RefsAnswer) -> String {
    let mut text = String::new();
    if let Some(first) = answer.references.first() {
        let _ = write!(
            text,
            "\n  {}  {}",
            first.span,
            first.line_text.to_string().trim()
        );
    }
    text
}

/// The target as the command line spells it.
fn named(target: &Selector) -> String {
    match target {
        Selector::Symbol { file, name, .. } => format!("{file}#{name}"),
        Selector::Anchor { file, anchor } => format!("{file}#{anchor}"),
        // The request refuses every other kind before a target is judged.
        Selector::File { file } | Selector::Place { file, .. } | Selector::Span { file, .. } => file.to_string(),
        Selector::Snippet { language } => language.clone(),
        Selector::Folder { folder } => folder.to_string(),
    }
}

fn refusal_words(refusal: &CanDeleteRefusal) -> String {
    match refusal {
        CanDeleteRefusal::NoTargets {} => "the request names no target".to_owned(),
        CanDeleteRefusal::TooManyTargets {} => {
            format!("the request names more than {MAX_TARGETS} targets")
        }
        CanDeleteRefusal::SymbolTargetRequired {} => "each target must name a symbol, file or document anchor".to_owned(),
        CanDeleteRefusal::Workspace { refusal } => refusal.to_string(),
    }
}
