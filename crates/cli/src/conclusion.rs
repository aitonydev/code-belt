use std::io::Write;
use std::process::ExitCode;

use ait_core::{CLIENT_FAILURE_EXIT, EXPECTATION_NOT_MET_EXIT, OutcomeKind, PROTOCOL_ERROR_EXIT, exit_code};

/// What a call leaves behind: the two streams and the exit code.
#[derive(Debug, Eq, PartialEq)]
pub(crate) struct Conclusion {
    pub(crate) stdout: String,
    pub(crate) stderr: String,
    pub(crate) exit: u8,
}

/// What a call leaves behind when its arguments start no operation. A request for help or for
/// the version is answered on standard output and ends with 0. Anything else is a command that
/// is not well formed: the message goes to standard error, and the call ends with 64. clap's own
/// exit code for it is 2, which is the code of an incomplete answer here, so clap never exits.
pub(crate) fn refuse(error: &clap::Error) -> Conclusion {
    let words = error.render().to_string().trim_end().to_owned();
    if error.use_stderr() {
        Conclusion { stdout: String::new(), stderr: words, exit: PROTOCOL_ERROR_EXIT }
    } else {
        Conclusion { stdout: words, stderr: String::new(), exit: 0 }
    }
}

/// Writes the two streams of `conclusion`. Its exit code, or the code of a client failure when
/// standard output cannot take the answer.
pub(crate) fn written(conclusion: &Conclusion) -> ExitCode {
    if !conclusion.stderr.is_empty() {
        let _ = writeln!(std::io::stderr(), "{}", conclusion.stderr);
    }
    if !conclusion.stdout.is_empty() && writeln!(std::io::stdout(), "{}", conclusion.stdout).is_err() {
        return ExitCode::from(CLIENT_FAILURE_EXIT);
    }
    ExitCode::from(conclusion.exit)
}

/// `conclusion` with its ending named on standard error, for a tool that asks for it.
pub(crate) fn named(conclusion: Conclusion, to_terminal: bool) -> Conclusion {
    match verdict(&conclusion, to_terminal) {
        Some(stderr) => Conclusion { stderr, ..conclusion },
        None => conclusion,
    }
}

/// The line that a pipeline cannot hide. A shell gives a pipeline the exit code of its last
/// command, so a reader of `tool … | filter` loses an ending that is not a complete yes. When
/// standard output is not a terminal and the call says nothing else on standard error, the
/// ending is named there. A complete answer says nothing.
fn verdict(conclusion: &Conclusion, to_terminal: bool) -> Option<String> {
    if to_terminal || conclusion.stdout.is_empty() || !conclusion.stderr.is_empty() {
        return None;
    }
    let exit = conclusion.exit;
    let ending = [
        (EXPECTATION_NOT_MET_EXIT, "the expectation is not met"),
        (
            exit_code(OutcomeKind::Incomplete),
            "incomplete: standard output holds only part of the answer",
        ),
        (
            exit_code(OutcomeKind::Refused),
            "refused: standard output holds the reason, not an answer",
        ),
        (
            exit_code(OutcomeKind::Unavailable),
            "unavailable: standard output names what is missing",
        ),
        (exit_code(OutcomeKind::Cancelled), "cancelled"),
    ]
    .into_iter()
    .find_map(|(code, words)| (code == exit).then_some(words))?;
    Some(format!("verdict: exit {exit}, {ending}"))
}

/// A count followed by its singular noun, with an s when the count is not one. Any unsigned
/// count is taken as it is, so that no caller casts it.
pub fn count_noun<N>(number: N, noun: &str) -> String
where
    N: Copy + std::fmt::Display + PartialEq + From<u8>,
{
    let plural = if number == N::from(1) { "" } else { "s" };
    format!("{number} {noun}{plural}")
}

#[cfg(test)]
mod tests {
    use super::{Conclusion, verdict};

    fn ended(exit: u8, stderr: &str) -> Conclusion {
        Conclusion { stdout: "answer".to_owned(), stderr: stderr.to_owned(), exit }
    }

    #[test]
    fn a_partial_answer_into_a_pipe_is_named_on_standard_error() {
        assert_eq!(
            verdict(&ended(2, ""), false).as_deref(),
            Some("verdict: exit 2, incomplete: standard output holds only part of the answer")
        );
    }

    #[test]
    fn a_complete_answer_a_terminal_and_a_diagnostic_say_nothing_more() {
        assert_eq!(verdict(&ended(0, ""), false), None);
        assert_eq!(verdict(&ended(2, ""), true), None);
        assert_eq!(verdict(&ended(3, "said already"), false), None);
    }
}
