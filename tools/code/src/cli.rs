//! The Code Belt command line. It builds a request of the contract from the arguments, asks the
//! internal crate, and gives the outcome to the host, which chooses the form and the exit code.

mod command;
mod declared;
mod graph;
mod matching;
mod text;

use std::process::ExitCode;

use ait_cli::mcp::run_serving;

#[cfg(test)]
use crate::cli::command::{Arguments, Operation, span, symbol};
use crate::cli::command::{answers, call, keeper, served, tool};

/// Runs the command line of `code-belt` with the arguments of this process, and returns its exit code.
pub fn run() -> ExitCode {
    if std::env::args_os()
        .nth(1)
        .is_some_and(|word| word == "keep")
    {
        return keeper();
    }
    run_serving(&tool(), served, answers(), call)
}

#[cfg(test)]
#[path = "cli/command/grammar_tests.rs"]
mod tests;
