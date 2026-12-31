use std::ffi::OsString;
use std::io::Read;
use std::num::NonZeroUsize;

use clap::Command;

use super::bind::ended_unread;
use super::binding::{Binding, Given};
use super::definition::Executable;
use crate::call::Call;
use crate::cancellation::Cancellation;
use crate::conclusion::Conclusion;
use crate::request::{self, Reason};
use crate::settled::Settled;
use crate::{Tool, surface};

/// Whether the words ask for JSON before any lone `--`, for a call that ends before its words
/// are read.
pub(super) fn asks_json(words: &[OsString]) -> bool {
    words
        .iter()
        .skip(1)
        .take_while(|word| *word != "--")
        .any(|word| word == "--json")
}

pub(super) fn settled(settled: Settled) -> Conclusion {
    Conclusion { stdout: settled.output, stderr: settled.diagnostic, exit: settled.exit }
}

/// What a settled call leaves behind; in a debug build, an ending that the operation does not
/// declare is named on standard error, and the exit code stays the code of the ending.
pub(super) fn checked(tool: &Tool, command: &str, settled: Settled) -> Conclusion {
    let undeclared = cfg!(debug_assertions)
        .then(|| tool.undeclared(command, settled.kind))
        .flatten();
    let stderr = [Some(settled.diagnostic), undeclared]
        .into_iter()
        .flatten()
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n");
    Conclusion { stdout: settled.output, stderr, exit: settled.exit }
}

impl<'t> Executable<'t> {
    /// One call, from its words to what it leaves behind; `input` is standard input.
    pub(super) fn conclude(&self, words: Vec<OsString>, cancellation: Cancellation, input: &mut dyn Read) -> Conclusion {
        let tool = match self.sound(&words) {
            Ok(tool) => tool,
            Err(refusal) => return refusal,
        };
        let call = Call { json: asks_json(&words), cancellation };
        let concluded = if request::requested(&words) {
            self.answer_request(&tool, words, call, input)
        } else {
            self.answer_options(&tool, words, call)
        };
        concluded.unwrap_or_else(|refusal| refusal)
    }

    /// A call through the options of its command line, or `describe`.
    fn answer_options(&self, tool: &Tool, words: Vec<OsString>, call: Call) -> Result<Conclusion, Conclusion> {
        let mut command = self.command_line(tool);
        let matches = command
            .try_get_matches_from_mut(words)
            .map_err(|error| crate::conclusion::refuse(&error))?;
        let call = Call { json: matches.get_flag(crate::JSON), ..call };
        if matches.subcommand_name() == Some(surface::DESCRIBE) {
            return Ok(Conclusion { stdout: tool.describe(call.json), stderr: String::new(), exit: 0 });
        }
        // The command line is made of the bindings, so the words that it read reach one.
        let reached = crate::frame::reached(command.get_name(), &matches);
        let leaf = std::iter::successors(Some(&matches), |level| {
            level.subcommand().map(|(_, below)| below)
        })
        .last()
        .unwrap_or(&matches);
        let bound = self
            .bound(&reached)
            .map_err(|error| crate::conclusion::refuse(&error))?;
        (bound.invoke)(Given::Options(leaf), leaf, &call)
            .map(|settled| checked(tool, bound.command, settled))
            .map_err(|unread| ended_unread(unread, &mut command))
    }

    /// A call that reads its request on standard input, up to the request limit.
    fn answer_request(
        &self,
        tool: &Tool,
        words: Vec<OsString>,
        call: Call,
        input: &mut dyn Read,
    ) -> Result<Conclusion, Conclusion> {
        let mut tree = self.tree(tool);
        tree.build();
        let (path, rest) = request::operation_words(&tree, words);
        let bound = self.bound(&path).map_err(|_| {
            let detail = format!("{path} answers no request on standard input");
            request::protocol_error(call.json, Reason::TakesNoRequest, &detail)
        })?;
        let mut options = request::with_request(bound.with_form((bound.admission)(Command::new(bound.command))));
        let matches = options
            .try_get_matches_from_mut(rest)
            .map_err(|error| crate::conclusion::refuse(&error))?;
        let call = Call { json: matches.get_flag(crate::JSON), ..call };
        let agreement = request::Agreement::check(&matches, tool, bound.command, bound.key)?;
        let limit = self.limit.unwrap_or(NonZeroUsize::MIN);
        let text = request::read_bounded(call.json, input, limit).map_err(|ended| agreement.conclude(ended))?;
        (bound.invoke)(Given::Text(&text), &matches, &call)
            .map(|settled| agreement.conclude(checked(tool, bound.command, settled)))
            .map_err(|unread| agreement.conclude(ended_unread(unread, &mut options)))
    }

    /// The binding of `command`, or clap's refusal of a command that is not an operation.
    fn bound(&self, command: &str) -> Result<&Binding<'t>, clap::Error> {
        self.bindings
            .iter()
            .find(|bound| bound.command == command)
            .ok_or_else(|| {
                clap::Error::raw(
                    clap::error::ErrorKind::InvalidSubcommand,
                    format!("{command} is not an operation\n"),
                )
            })
    }
}
