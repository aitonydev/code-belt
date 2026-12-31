use crate::call::Call;
use crate::cancellation::Cancellation;
use crate::conclusion::{Conclusion, refuse, written};
use crate::frame::{command, reached};
use crate::settled::Settled;
use crate::{JSON, Tool, surface};
use std::ffi::OsString;
use std::process::ExitCode;

use clap::Parser;

/// One call, from its words to what it leaves behind. `words` starts with the program name.
///
/// A panic of the operation ends as `unavailable`. With the tool's contract, `describe` is
/// answered here, and in a debug build an ending that the operation does not declare is named on
/// standard error; the exit code stays the code of the ending.
pub(crate) fn conclude<Arguments: Parser>(
    words: impl IntoIterator<Item = OsString>,
    cancellation: Cancellation,
    tool: Option<&Tool>,
    operation: impl FnOnce(&Call, Arguments) -> Settled,
) -> Conclusion {
    concluded(words, cancellation, tool, operation).unwrap_or_else(|refusal| refusal)
}

/// [`conclude`], with a call that starts no operation ending early as its refusal.
pub(crate) fn concluded<Arguments: Parser>(
    words: impl IntoIterator<Item = OsString>,
    cancellation: Cancellation,
    tool: Option<&Tool>,
    operation: impl FnOnce(&Call, Arguments) -> Settled,
) -> Result<Conclusion, Conclusion> {
    let mut command = command::<Arguments>(tool);
    let matches = command
        .try_get_matches_from_mut(words)
        .map_err(|error| refuse(&error))?;
    // clap writes the value of a global option into every level of the matches, so the first
    // level knows `--json` wherever it stood. The test of the places of `--json` holds this.
    let json = matches.get_flag(JSON);
    if let Some(tool) = tool
        && matches.subcommand_name() == Some(surface::DESCRIBE)
    {
        return Ok(Conclusion { stdout: tool.describe(json), stderr: String::new(), exit: 0 });
    }
    let arguments = Arguments::from_arg_matches(&matches).map_err(|error| refuse(&error.format(&mut command)))?;
    let call = Call { json, cancellation };
    let reached = reached(command.get_name(), &matches);
    let settled = call.guarded(&reached, || operation(&call, arguments));
    let stderr = tool
        .filter(|_| cfg!(debug_assertions))
        .and_then(|tool| tool.undeclared(&reached, settled.kind))
        .unwrap_or(settled.diagnostic);
    Ok(Conclusion { stdout: settled.output, stderr, exit: settled.exit })
}

/// Runs one call of an executable, from the arguments of the process to its exit code.
///
/// `Arguments` is the command line of the tool, as a clap type: its operations and their
/// options. A command that is not well formed ends with exit code 64 and never reaches the tool.
/// A signal to interrupt or to terminate sets the cancellation of the call.
pub fn run<Arguments: Parser>(tool: impl FnOnce(&Call, Arguments) -> Settled) -> ExitCode {
    frame(|words, cancellation| conclude(words, cancellation, None, tool))
}

/// The frame of one process: it watches the signals, concludes the call from the words of the
/// process, and writes the two streams.
pub(crate) fn frame(conclude: impl FnOnce(Vec<OsString>, Cancellation) -> Conclusion) -> ExitCode {
    let cancellation = Cancellation::default();
    cancellation.watch_signals();
    written(&conclude(std::env::args_os().collect(), cancellation))
}

/// The ending of a command line that clap stopped before any operation: help or the version on
/// standard output with 0, and anything else on standard error with 64, as every call of the
/// host ends it. A surface that reads a command line of its own, such as `serve`, ends with it.
pub fn clap_ending(error: &clap::Error) -> ExitCode {
    written(&refuse(error))
}
