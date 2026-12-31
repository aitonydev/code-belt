use crate::{JSON, Tool, surface};

use ait_core::{CLIENT_FAILURE_EXIT, EXPECTATION_NOT_MET_EXIT, OutcomeKind, PROTOCOL_ERROR_EXIT, exit_code};
use clap::{Arg, ArgAction, ArgMatches, Command, Parser};

/// What each exit code means, for `--help`. The codes of the endings come from
/// [`exit_code`], so the table and the codes cannot drift apart.
fn exit_codes_help() -> String {
    let ending = |kind: OutcomeKind| match kind {
        OutcomeKind::Answered => "answered; with an expectation, it is met; also help and the version",
        OutcomeKind::Incomplete => "incomplete: the listed part is real, and the evidence gaps are named",
        OutcomeKind::Refused => "refused: the outcome names the reason",
        OutcomeKind::Unavailable => {
            "unavailable: something the operation needs is missing, and the outcome names the command that gets it"
        }
        OutcomeKind::Cancelled => "cancelled, after a signal to interrupt or to terminate",
    };
    let mut rows: Vec<(u8, &str)> = OutcomeKind::ALL
        .into_iter()
        .map(|kind| (exit_code(kind), ending(kind)))
        .collect();
    rows.extend([
        (
            EXPECTATION_NOT_MET_EXIT,
            "answered, and the expectation is not met",
        ),
        (
            PROTOCOL_ERROR_EXIT,
            "the command was not well formed; it never reached the tool",
        ),
        (
            CLIENT_FAILURE_EXIT,
            "the outcome could not be written to standard output",
        ),
    ]);
    rows.sort_unstable();
    let lines: Vec<String> = rows
        .iter()
        .map(|(code, meaning)| format!("  {code:<4} {meaning}"))
        .collect();
    format!("Exit codes:\n{}", lines.join("\n"))
}

/// The command of a tool, with what the frame adds to every tool: the option `--json`, at any
/// place of the command line, and the table of exit codes in its help. With the tool's contract
/// it also has `describe`, and the version line names the build.
pub(crate) fn command<Arguments: Parser>(tool: Option<&Tool>) -> Command {
    framed(Arguments::command(), tool)
}

/// [`command`] for a command line that is already built: the shared facade composes its own.
pub(crate) fn framed(command: Command, tool: Option<&Tool>) -> Command {
    let command = command.arg(
        Arg::new(JSON)
            .long(JSON)
            .global(true)
            .action(ArgAction::SetTrue)
            .help("Print the outcome as JSON, in the form of the contract"),
    );
    let command = with_exit_codes(command, &exit_codes_help());
    let Some(tool) = tool else {
        return command;
    };
    // clap keeps a version as a static text unless its feature `string` is on; the line is made
    // once for each process, so it is kept for the life of the process.
    let version: &'static str = Box::leak(tool.build().line().into_boxed_str());
    command.version(version).subcommand(
        Command::new(surface::DESCRIBE).about(
            "List the operations of this tool, what each may change, how it can end, and what this machine lacks for each",
        ),
    )
}

/// The command with the table of exit codes after the help of each of its levels.
fn with_exit_codes(command: Command, table: &str) -> Command {
    command
        .after_help(table.to_owned())
        .mut_subcommands(|below| with_exit_codes(below, table))
}

/// The words of the command that `matches` reached: `code-belt change rename`.
pub(crate) fn reached(name: &str, matches: &ArgMatches) -> String {
    let mut words = vec![name.to_owned()];
    let mut level = matches;
    while let Some((word, below)) = level.subcommand() {
        words.push(word.to_owned());
        level = below;
    }
    words.join(" ")
}
