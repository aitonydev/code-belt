//! The faults of a tool's command line and of each operation against its contract.
use clap::{Command, Parser};

use super::tool::Tool;
use ait_core::OperationEntry;

/// The faults of a tool's command line against the one grammar ([`crate::grammar::grammar_faults`]) and
/// against its contract.
///
/// The commands of the command line, less its second readings, are the commands of the
/// operation list, in its order. The help sentence of each is the question of its operation. An
/// option `--apply` is there exactly when the operation is `previewed`. Each second reading
/// names an operation of the list. The test of each executable expects no fault.
pub fn surface_faults<Arguments: Parser>(tool: &Tool) -> Vec<String> {
    let mut command = crate::frame::command::<Arguments>(Some(tool));
    command.build();
    let commands = crate::grammar::commands::<Arguments>();
    let readings: Vec<&str> = tool
        .readings
        .iter()
        .map(|reading| reading.command)
        .collect();
    let mut faults = crate::grammar::grammar_faults::<Arguments>();
    let declared: Vec<&str> = tool
        .declared
        .iter()
        .map(|operation| operation.command.as_str())
        .collect();
    let read: Vec<&str> = commands
        .iter()
        .map(String::as_str)
        .filter(|found| !readings.contains(found))
        .collect();
    if read != declared {
        faults.push(format!(
            "the command line has the commands {read:?}, and the contract {declared:?}"
        ));
    }
    let section = tool.description_section.map(|section| section.key);
    if section != tool.declared_section.as_deref() {
        faults.push(format!(
            "the section of describe is {section:?}, and the contract declares {:?}",
            tool.declared_section
        ));
    }
    faults.extend(
        tool.readings
            .iter()
            .filter(|reading| !declared.contains(&reading.of) || !commands.iter().any(|c| c == reading.command))
            .map(|reading| {
                format!(
                    "{} is a second reading of {}, and one of them is not there",
                    reading.command, reading.of
                )
            }),
    );
    faults.extend(
        tool.declared.iter().flat_map(|operation| {
            find(&command, &operation.command).map_or_default(|found| operation_faults(found, operation))
        }),
    );
    faults
}

/// The faults of one operation's command against its declaration.
fn operation_faults(found: &Command, operation: &OperationEntry) -> Vec<String> {
    let about = found.get_about().map(ToString::to_string);
    let long = found.get_long_about().map(ToString::to_string);
    let apply = found
        .get_arguments()
        .any(|argument| argument.get_long() == Some("apply"));
    let name = &operation.command;
    [
        (
            about.as_deref() != Some(operation.summary.as_str()),
            format!(
                "{name}: its help says {about:?}, and its question is {:?}",
                operation.summary
            ),
        ),
        (
            long.is_some_and(|long| long != operation.summary),
            format!("{name}: its long help is a second sentence beside its question"),
        ),
        (
            apply != operation.previewed,
            format!(
                "{name}: --apply is {}, and the operation is {}previewed",
                if apply { "there" } else { "missing" },
                if operation.previewed { "" } else { "not " }
            ),
        ),
    ]
    .into_iter()
    .filter_map(|(fault, words)| fault.then_some(words))
    .chain(host_option_faults(found, operation))
    .collect()
}

/// Each option that the contract declares beside the request must be on the command, taking
/// exactly the values declared: a generated caller types it from the declaration.
fn host_option_faults(found: &Command, operation: &OperationEntry) -> Vec<String> {
    operation
        .host_options
        .iter()
        .filter_map(|option| {
            let spelled: Option<Vec<String>> = found
                .get_arguments()
                .find(|argument| argument.get_long() == Some(option.name.as_str()))
                .map(|argument| {
                    argument
                        .get_possible_values()
                        .iter()
                        .map(|value| value.get_name().to_owned())
                        .collect()
                });
            (spelled.as_ref() != Some(&option.values)).then(|| {
                format!(
                    "{}: --{} takes {spelled:?}, and the contract declares {:?}",
                    operation.command, option.name, option.values
                )
            })
        })
        .collect()
}

/// The command of `path`, whose first word is the name of the tool.
fn find<'c>(command: &'c Command, path: &str) -> Option<&'c Command> {
    path.split(' ')
        .skip(1)
        .try_fold(command, |below, word| below.find_subcommand(word))
}
