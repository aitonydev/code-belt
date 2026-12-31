use clap::{ArgMatches, Command};

use super::binding::{Binding, Given, Unread};
use super::definition::Executable;
use super::served::ServedOperation;

impl<'t> Executable<'t> {
    /// `command` with the admission of each kind once, and an option that two kinds declare
    /// alike once, so its one value reaches every kind that declares it. `serve` reads these
    /// once, so a served call is admitted from what the server was started with and never from
    /// its request.
    #[must_use]
    pub fn with_admissions(&self, command: Command) -> Command {
        self.admissions().fold(command, |command, bound| {
            let declared = (bound.admission)(Command::new("admission"));
            let known = |command: &Command, id: &clap::Id| command.get_arguments().any(|arg| arg.get_id() == id);
            let grouped = declared.get_groups().fold(command, |command, group| {
                let id = group.get_id();
                if command.get_groups().any(|known| known.get_id() == id) {
                    command
                } else {
                    command.group(group.clone())
                }
            });
            declared.get_arguments().fold(grouped, |command, arg| {
                if known(&command, arg.get_id()) {
                    command
                } else {
                    command.arg(arg.clone())
                }
            })
        })
    }

    /// Each bound operation as `serve` answers it, admitted from `matches`, the matches of a
    /// command line made by [`Executable::with_admissions`]. An operation whose adapter says
    /// `SERVED = false` is not among them.
    #[must_use]
    pub fn served(self, matches: &ArgMatches) -> Vec<ServedOperation<'t>> {
        self.bindings
            .into_iter()
            .filter(|bound| bound.served)
            .map(|bound| {
                let (key, invoke, admission) = (bound.key, bound.invoke, matches.clone());
                ServedOperation {
                    key,
                    question: bound.question,
                    properties: bound.properties,
                    answer: Box::new(
                        move |call, params| match invoke(Given::Served(params), &admission, call) {
                            Ok(settled) => Ok(settled),
                            Err(Unread::Served(detail)) => Err(format!("the request of {key}: {detail}")),
                            Err(Unread::Command(error)) => Err(error.to_string()),
                            Err(Unread::Concluded(conclusion)) => Err(conclusion.stderr),
                        },
                    ),
                }
            })
            .collect()
    }

    /// The first binding of each kind of admission, which `serve` reads once.
    pub(super) fn admissions(&self) -> impl Iterator<Item = &Binding<'t>> {
        self.bindings
            .iter()
            .enumerate()
            .filter_map(|(index, bound)| {
                let first = !self
                    .bindings
                    .iter()
                    .take(index)
                    .any(|earlier| earlier.admission_type == bound.admission_type);
                first.then_some(bound)
            })
    }
}
