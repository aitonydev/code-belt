//! `code-belt ask`: several read questions in one call. Each line of standard input is one command, read
//! and answered as the command line reads and answers it, so every question keeps its own options
//! and verdict, and they share the kept session of the workspace.

use std::num::NonZeroU32;

use ait_cli::{Call, Settled};
use ait_core::{Outcome, OutcomeKind};
use clap::Parser;
use code_contract::{ASK_MAX_BYTES, Ask, AskAnswer, AskGap, AskOutcome, AskPart, AskRefusal, MAX_QUESTIONS};

use super::spoken::{changes, command_line, reads_input};
use super::{Arguments, stdin_text};
use crate::cli::text;

const NOT_ASKED: &str =
    "`ask` answers questions: it runs no command that changes something or reads standard input. Run this one on its own";

/// `code-belt ask` from its command line.
pub(super) fn ask_call(call: &Call) -> Settled {
    match asked() {
        Ok(request) => settle_ask(call, &request),
        Err(reason) => refused(call, AskRefusal::NotRead { reason }),
    }
}

/// The questions of standard input: one a line, with the quotes of a shell. A blank line and a
/// comment hold none.
fn asked() -> Result<Ask, String> {
    let text = stdin_text::read(ASK_MAX_BYTES).map_err(|fault| fault.to_string())?;
    let questions = (1..)
        .zip(text.lines())
        .map(|(number, line): (u32, _)| shlex::split(line).ok_or_else(|| format!("line {number}: its quotes do not close")))
        .filter(|words| !words.as_ref().is_ok_and(Vec::is_empty))
        .collect::<Result<_, _>>()?;
    Ok(Ask { questions })
}

/// Every question in order, then one ending that is no better than the worst of them.
pub(crate) fn settle_ask(call: &Call, request: &Ask) -> Settled {
    if let Some(refusal) = unfit(request) {
        return refused(call, refusal);
    }
    let (mut parts, mut gaps, mut ends) = (Vec::new(), Vec::new(), Vec::new());
    for (question, words) in (1..).filter_map(NonZeroU32::new).zip(&request.questions) {
        if call.cancelled().is_cancelled() {
            return call.settle(&AskOutcome::Cancelled {}, text::ask);
        }
        let ended = one(call, words);
        if ended.kind() != OutcomeKind::Answered {
            gaps.push(AskGap { question });
        }
        parts.push(AskPart { words: words.clone(), output: ended.output().to_owned() });
        ends.push(ended);
    }
    let population = u32::try_from(parts.len()).unwrap_or(u32::MAX);
    let outcome = AskOutcome::settle(AskAnswer { parts }, population, gaps);
    ends.iter()
        .fold(call.settle(&outcome, text::ask), Settled::no_better_than)
}

const fn unfit(request: &Ask) -> Option<AskRefusal> {
    match request.questions.len() {
        0 => Some(AskRefusal::NoQuestions {}),
        count if count > MAX_QUESTIONS => Some(AskRefusal::TooManyQuestions {}),
        _ => None,
    }
}

fn refused(call: &Call, refusal: AskRefusal) -> Settled {
    call.settle(&AskOutcome::Refused { refusal }, text::ask)
}

/// One question, answered as its command line answers it.
fn one(call: &Call, words: &[String]) -> Settled {
    match Arguments::try_parse_from(command_line(words)) {
        Ok(arguments) if changes(&arguments.operation) || reads_input(&arguments.operation) => not_asked(call, NOT_ASKED),
        Ok(arguments) => super::commands::call(call, arguments),
        Err(error) => not_asked(call, error.render().to_string().trim_end()),
    }
}

/// The ending of a line that is no question, or whose words are no command.
fn not_asked(call: &Call, reason: &str) -> Settled {
    let outcome: Outcome<(), (), String> = Outcome::Refused { refusal: reason.to_owned() };
    call.settle(&outcome, |_| format!("refused: {reason}"))
}
