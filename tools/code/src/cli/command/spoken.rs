//! The command line of Code Belt as the one MCP tool of `code-belt serve`. A model spells a call as it
//! would in a shell, so the tool list holds one short entry and an answer is the text that the
//! command line prints.

use ait_cli::{Call, Settled};
use clap::error::ErrorKind;
use clap::{CommandFactory, Parser};

use super::grammar::{Arguments, Change, Declared, Operation, Own, Session};

pub(super) const NAME: &str = "code-belt";

pub(super) const DESCRIPTION: &str = "Ask about a declaration, its uses or change impact. Pass command words in `args`: \
find Name · refs path#Name · can-delete path#Name … · uses path#Name · show path[#Name] · unused folder · reach --file path. \
Use the declaring file. Only servers started with --allow-changes accept change commands, including previews. \
Preview with change rename path#Name NewName. Apply only with authorization.";

pub(super) const INSTRUCTIONS: &str = "Use Code Belt for symbol questions and text search for literal text. \
You MUST check the verdict and gaps before acting. Incomplete cannot establish absence. Check the diff and receipt after any write, even if verification fails.";

const NO_CHANGES: &str =
    "this server answers no command that changes something; start it with `code-belt serve --allow-changes`";

const NO_INPUT: &str =
    "this command reads standard input, which carries the protocol here, so this server does not answer it; run it in a shell";

/// Answers the words of one command line, as `code-belt` answers them in a shell.
pub(super) fn speak(call: &Call, words: &[String], allow_changes: bool) -> Result<Settled, clap::Error> {
    let arguments = Arguments::try_parse_from(command_line(words))?;
    if reads_input(&arguments.operation) {
        return Err(Arguments::command().error(ErrorKind::ArgumentConflict, NO_INPUT));
    }
    if !allow_changes && changes(&arguments.operation) {
        return Err(Arguments::command().error(ErrorKind::ArgumentConflict, NO_CHANGES));
    }
    Ok(super::commands::call(call, arguments))
}

/// Whether a command plans or makes a change, as the typed operations of `serve` count it.
pub(super) const fn changes(operation: &Operation) -> bool {
    match operation {
        Operation::Change(Change::List(_)) => false,
        Operation::Change(_) | Operation::Own(Own::Setup(_) | Own::Session(Session::Stop(_))) => true,
        _ => false,
    }
}

/// Whether a command reads standard input, where a server would read the next request instead.
pub(super) const fn reads_input(operation: &Operation) -> bool {
    match operation {
        Operation::Change(Change::Input(_)) | Operation::Own(Own::Ask) => true,
        Operation::Declared(Declared::Show(shown)) => shown.stdin,
        _ => false,
    }
}

/// The words behind the program name.
pub(super) fn command_line(words: &[String]) -> impl Iterator<Item = &str> {
    std::iter::once(NAME).chain(words.iter().map(String::as_str))
}

#[cfg(test)]
mod tests {
    use super::{Arguments, changes, command_line};
    use clap::Parser;

    fn words(line: &str) -> Vec<String> {
        line.split(' ').map(str::to_owned).collect()
    }

    #[test]
    fn only_a_command_that_plans_or_makes_a_change_counts_as_one() {
        let changing = |line: &str| {
            let arguments = Arguments::try_parse_from(command_line(&words(line))).expect("a command of the grammar");
            changes(&arguments.operation)
        };
        assert!(changing("change rename src/a.py#Name Other"));
        assert!(changing("session stop"));
        assert!(!changing("change list src/a.py:1:1"));
        assert!(!changing("refs src/a.py#Name"));
        assert!(!changing("session status"));
    }
}
