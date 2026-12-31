//! The text of `ask`: the verdict of the whole call, then each question with what its command
//! prints.

use ait_core::Outcome;
use code_contract::{AskAnswer, AskOutcome, AskPart};

use ait_cli::count_noun as count;

pub(crate) fn ask(outcome: &AskOutcome) -> String {
    match outcome {
        Outcome::Answered { value, coverage } => parts(
            format!("answered: {}", questions(coverage.population)),
            value,
        ),
        Outcome::Incomplete { value, coverage } => parts(
            format!(
                "incomplete: {} of {} without a complete answer",
                coverage.gaps().len(),
                questions(coverage.population())
            ),
            value,
        ),
        Outcome::Refused { refusal } => format!("refused: {refusal}"),
        Outcome::Unavailable { missing } => missing.to_string(),
        Outcome::Cancelled {} => "cancelled: the questions were stopped before all were answered".to_owned(),
    }
}

fn questions(population: u32) -> String {
    count(
        usize::try_from(population).unwrap_or(usize::MAX),
        "question",
    )
}

fn parts(verdict: String, answer: &AskAnswer) -> String {
    let each = answer.parts.iter().map(part);
    std::iter::once(verdict)
        .chain(each)
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// One question as it is spelled in a shell, over what it prints.
fn part(part: &AskPart) -> String {
    let words = part.words.iter().map(String::as_str);
    let line = shlex::try_join(words).unwrap_or_else(|_| part.words.join(" "));
    format!("== {line}\n{}", part.output.trim_end())
}
