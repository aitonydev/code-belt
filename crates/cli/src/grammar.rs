use crate::frame::command;

use clap::{Command, Parser};

/// The faults of a tool's command line against the one grammar of this repository.
///
/// Every operation and every option has a sentence of help, because an agent learns a tool from
/// `--help`. An option has one spelling: a long name of lower-case words joined by `-`, and no
/// short name. The test of each executable expects no fault.
pub fn grammar_faults<Arguments: Parser>() -> Vec<String> {
    let mut command = command::<Arguments>(None);
    command.build();
    command_faults(&command)
}

/// The faults of a built command against the one grammar ([`grammar_faults`]), sorted.
pub(crate) fn command_faults(command: &Command) -> Vec<String> {
    fn walk(command: &Command, path: &str, faults: &mut Vec<String>) {
        if command.get_about().is_none() {
            faults.push(format!("{path}: the command has no sentence of help"));
        }
        for option in command.get_arguments() {
            let name = option.get_id().as_str();
            if matches!(name, "help" | "version") {
                continue;
            }
            let long_fault = option.get_long().filter(|long| {
                !long.split('-').all(|word| {
                    !word.is_empty()
                        && word
                            .chars()
                            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
                })
            });
            let checks = [
                (
                    option.get_help().is_none(),
                    format!("{path}: {name} has no sentence of help"),
                ),
                (
                    option.get_short().is_some(),
                    format!("{path}: {name} has a short name"),
                ),
                (
                    long_fault.is_some(),
                    format!(
                        "{path}: --{} is not lower-case words joined by -",
                        long_fault.unwrap_or_default()
                    ),
                ),
            ];
            faults.extend(
                checks
                    .into_iter()
                    .filter_map(|(failed, fault)| failed.then_some(fault)),
            );
        }
        for operation in command.get_subcommands() {
            if operation.get_name() == "help" {
                continue;
            }
            walk(
                operation,
                &format!("{path} {}", operation.get_name()),
                faults,
            );
        }
    }
    let mut faults = Vec::new();
    walk(command, command.get_name(), &mut faults);
    faults.sort();
    faults.dedup();
    faults
}

/// The commands of a tool that run an operation, as a person writes them: `code-belt refs`,
/// `transcript query sessions`. They are in the order of their declaration.
///
/// The test of each executable compares them with the commands of the contract's operation
/// list, so the command line and the contract cannot name an operation in two ways.
pub fn commands<Arguments: Parser>() -> Vec<String> {
    fn walk(command: &Command, path: &str, found: &mut Vec<String>) {
        let mut below = command
            .get_subcommands()
            .filter(|operation| operation.get_name() != "help")
            .peekable();
        if below.peek().is_none() {
            found.push(path.to_owned());
        }
        for operation in below {
            walk(
                operation,
                &format!("{path} {}", operation.get_name()),
                found,
            );
        }
    }
    let mut command = command::<Arguments>(None);
    command.build();
    let mut found = Vec::new();
    walk(&command, command.get_name(), &mut found);
    found
}
