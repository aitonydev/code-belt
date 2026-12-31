//! A request on standard input: `<tool> <operation> --request - [--json]`.
//!
//! A tool lists the operations that answer a request, each with the function that the options
//! of its command line also call, and starts in [`run_answering`]. The host reads one JSON
//! request from standard input, admits it with the operation's own request type, reads the
//! options that are not part of the request (its admission, such as code's `--workspace`), and
//! calls that function. So a request and the options reach one answer.
//!
//! A request that cannot be admitted ends with 64, the code of a command that is not well
//! formed. With `--json` the host writes its typed refusal on standard output, because a typed
//! caller can send a request that this executable cannot read; without it, the words go to
//! standard error.

use std::ffi::OsString;
use std::io::Read;

use ait_core::{Operation, PROTOCOL_ERROR_EXIT};
use clap::{Arg, ArgAction, ArgMatches, Args, Command, FromArgMatches, Parser};

use crate::JSON;
use crate::call::Call;
use crate::cancellation::Cancellation;
use crate::conclusion::Conclusion;
use crate::conclusion::refuse;
use crate::settled::Settled;

/// The option that names where the request comes from. Only `-`, standard input, is read.
const REQUEST: &str = "request";

/// One operation that answers a request on standard input.
pub struct Answer<'t> {
    command: &'static str,
    answer: Box<dyn FnOnce(Asked<'_>) -> Conclusion + 't>,
}

impl std::fmt::Debug for Answer<'_> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Answer")
            .field("command", &self.command)
            .finish_non_exhaustive()
    }
}

/// What the host gives an answer: the call, the request as text, and the words after the
/// operation's own words.
struct Asked<'a> {
    command: &'static str,
    words: Vec<OsString>,
    input: &'a mut dyn Read,
    cancellation: Cancellation,
    tool: &'a crate::Tool,
}

/// The operation `O`, answered by `answer` from its request and the admission `A`: the options
/// of its command line that are not part of the request. `A` is `()` when there are none.
///
/// `answer` is the function that the command line's own path also calls once it has built the
/// request, so both reach the same outcome.
pub fn answer<'t, O, A>(answer: impl FnOnce(&Call, O, A) -> Settled + 't) -> Answer<'t>
where
    O: Operation + 'static,
    A: Args + FromArgMatches,
{
    Answer {
        command: O::COMMAND,
        answer: Box::new(move |asked: Asked<'_>| {
            let command = asked.command;
            match admit::<O, A>(asked) {
                Ok((call, request, admission, agreement)) => {
                    let settled = call.guarded(command, || answer(&call, request, admission));
                    agreement.conclude(Conclusion { stdout: settled.output, stderr: settled.diagnostic, exit: settled.exit })
                }
                Err(refusal) => refusal,
            }
        }),
    }
}

/// The call, the request and the admission of an asked operation, or the refusal that ends it.
fn admit<O, A>(asked: Asked<'_>) -> Result<(Call, O, A, Agreement), Conclusion>
where
    O: Operation + 'static,
    A: Args + FromArgMatches,
{
    let options = with_request(A::augment_args(Command::new(asked.command)));
    let matches: ArgMatches = options
        .try_get_matches_from(asked.words)
        .map_err(|error| refuse(&error))?;
    let agreement = Agreement::check(&matches, asked.tool, asked.command, O::KEY)?;
    let admission = A::from_arg_matches(&matches).map_err(|error| refuse(&error))?;
    let json = matches.get_flag(JSON);
    let request = read_request(json, asked.input).map_err(|ended| agreement.conclude(ended))?;
    let call = Call { json, cancellation: asked.cancellation };
    Ok((call, request, admission, agreement))
}

/// The words of an operation that reads its request on standard input: its admission, which
/// `command` holds, then `--request -` and `--json`. No option of the request is among them, so a
/// request cannot be mixed with the options that would build it.
pub(crate) fn with_request(command: Command) -> Command {
    command
        .no_binary_name(true)
        .arg(
            Arg::new(REQUEST)
                .long(REQUEST)
                .required(true)
                .value_parser(["-"])
                .help("Read the request of the operation as JSON from standard input"),
        )
        .arg(Arg::new(JSON).long(JSON).action(ArgAction::SetTrue))
        .arg(
            Arg::new("contract")
                .long("contract")
                .requires(JSON)
                .help("Require this contract identity before request admission"),
        )
}

/// The request of the operation `O` on `input`, or the typed refusal of text that is not one.
fn read_request<O: Operation>(json: bool, input: &mut dyn Read) -> Result<O, Conclusion> {
    let mut text = String::new();
    input
        .read_to_string(&mut text)
        .map_err(|error| protocol_error(json, Reason::UnreadableInput, &error.to_string()))?;
    parse_request(json, &text)
}

/// The text on `input`, read up to `limit` bytes and never more, or the typed refusal of input
/// that is longer, unreadable or not UTF-8. A request of exactly `limit` bytes is read; one byte
/// more is refused before any of it is parsed.
pub(crate) fn read_bounded(json: bool, input: &mut dyn Read, limit: std::num::NonZeroUsize) -> Result<String, Conclusion> {
    let mut bytes = Vec::new();
    let most = u64::try_from(limit.get()).unwrap_or(u64::MAX);
    input
        .take(most.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|error| protocol_error(json, Reason::UnreadableInput, &error.to_string()))?;
    if bytes.len() > limit.get() {
        let detail = format!(
            "the request is longer than the limit of this executable, {} bytes",
            limit.get()
        );
        return Err(protocol_error(json, Reason::RequestTooLarge, &detail));
    }
    // The words of `read_to_string`, so that a request that is not UTF-8 is refused alike on
    // every path.
    String::from_utf8(bytes).map_err(|_| {
        protocol_error(
            json,
            Reason::UnreadableInput,
            "stream did not contain valid UTF-8",
        )
    })
}

/// The request of the operation `O` in `text`, or the typed refusal of text that is not one.
pub(crate) fn parse_request<O: serde::de::DeserializeOwned>(json: bool, text: &str) -> Result<O, Conclusion> {
    serde_json::from_str(text).map_err(|error| {
        let reason = if error.is_data() {
            Reason::NotARequestOfThisOperation
        } else {
            Reason::MalformedRequest
        };
        protocol_error(json, reason, &error.to_string())
    })
}

pub(crate) use ait_core::ProtocolErrorReason as Reason;

#[expect(
    clippy::expect_used,
    reason = "the refusal has string fields and a unit enum, which serde_json always writes"
)]
pub(crate) fn protocol_error(json: bool, reason: Reason, detail: &str) -> Conclusion {
    let error = ait_core::ProtocolError::Unadmitted { reason, detail: detail.to_owned() };
    let (stdout, stderr) = if json {
        let line = serde_json::to_string(&error).expect("a refusal is JSON");
        (line, String::new())
    } else {
        let reason = serde_json::to_string(&reason).expect("a reason is JSON");
        (
            String::new(),
            format!(
                "the request on standard input was not admitted: {}: {detail}",
                reason.trim_matches('"')
            ),
        )
    };
    Conclusion { stdout, stderr, exit: PROTOCOL_ERROR_EXIT }
}

/// Whether the words ask for a request on standard input: `--request` before any lone `--`.
pub(crate) fn requested(words: &[OsString]) -> bool {
    words
        .iter()
        .skip(1)
        .take_while(|word| *word != "--")
        .filter_map(|word| word.to_str())
        .any(|word| word == "--request" || word.starts_with("--request="))
}

/// The operation that the words of a request call name, its longest run of command words after
/// the program name, and the words after it.
pub(crate) fn operation_words(tree: &Command, words: Vec<OsString>) -> (String, Vec<OsString>) {
    let mut path = tree.get_name().to_owned();
    let mut level = tree;
    let mut rest = words.into_iter().skip(1).peekable();
    while let Some(next) = rest
        .peek()
        .and_then(|word| word.to_str())
        .and_then(|word| level.find_subcommand(word))
        .filter(|found| found.get_name() != "help")
    {
        path = format!("{path} {}", next.get_name());
        level = next;
        rest.next();
    }
    (path, rest.collect())
}

/// One call that carries a request: the operation is the longest run of command words after the
/// program name, and the other words are its admission, `--request -` and `--json`.
fn conclude_request<Arguments: Parser>(
    tool: &crate::Tool,
    words: Vec<OsString>,
    cancellation: Cancellation,
    answers: Vec<Answer<'_>>,
    input: &mut dyn Read,
) -> Conclusion {
    let mut command = Arguments::command();
    command.build();
    let (path, words) = operation_words(&command, words);
    let json = words.iter().any(|word| word == "--json");
    match answers.into_iter().find(|answer| answer.command == path) {
        Some(found) => (found.answer)(Asked { command: found.command, words, input, cancellation, tool }),
        None => protocol_error(
            json,
            Reason::TakesNoRequest,
            &format!("{path} answers no request on standard input"),
        ),
    }
}

/// Runs one call of an executable and answers a request on standard input for each operation of
/// `answers`.
pub fn run_answering<Arguments: Parser>(
    tool: &crate::Tool,
    answers: Vec<Answer<'_>>,
    operation: impl FnOnce(&Call, Arguments) -> Settled,
) -> std::process::ExitCode {
    crate::dispatch::frame(|words, cancellation| {
        tool.concluded(if requested(&words) {
            conclude_request::<Arguments>(tool, words, cancellation, answers, &mut std::io::stdin())
        } else {
            crate::dispatch::conclude(words, cancellation, Some(tool), operation)
        })
    })
}

mod agreement;
pub(crate) use agreement::Agreement;

#[cfg(test)]
mod tests;
