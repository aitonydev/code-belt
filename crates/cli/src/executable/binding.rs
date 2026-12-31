use std::any::TypeId;

use ait_core::Properties;
use clap::{ArgMatches, Command};
use serde_json::Value;

use crate::call::Call;
use crate::conclusion::Conclusion;
use crate::settled::Settled;
use crate::surface;

/// Where the request of one call comes from.
pub(super) enum Given<'a> {
    /// The options of the command line, read into these matches.
    Options(&'a ArgMatches),
    /// The text of a request on standard input.
    Text(&'a str),
    /// The parameters of a served call.
    Served(Value),
}

/// A call that never reached its operation.
pub(super) enum Unread {
    /// The options did not build a request: 64, with clap's words.
    Command(clap::Error),
    /// The request on standard input was refused: 64, already written.
    Concluded(Conclusion),
    /// The parameters of a served call are not a request of the operation.
    Served(String),
}

/// One call of a bound operation: its request, the matches that hold its admission, the call.
pub(super) type Invoke<'t> = Box<dyn Fn(Given<'_>, &ArgMatches, &Call) -> Result<Settled, Unread> + 't>;

/// One operation as it is bound.
pub(super) struct Binding<'t> {
    pub(super) command: &'static str,
    pub(super) key: &'static str,
    pub(super) question: &'static str,
    pub(super) request: TypeId,
    pub(super) request_name: &'static str,
    pub(super) properties: Properties,
    pub(super) options: fn(Command) -> Command,
    pub(super) admission: fn(Command) -> Command,
    pub(super) admission_type: TypeId,
    /// Whether the adapter declares a protocol form, so that the command takes `--form`.
    pub(super) protocol: bool,
    /// Whether `serve` lists and answers it.
    pub(super) served: bool,
    pub(super) invoke: Invoke<'t>,
}

impl Binding<'_> {
    pub(super) fn words(&self) -> Vec<&'static str> {
        self.command.split(' ').skip(1).collect()
    }

    /// Its options against the host's own and against its admission, and `--apply` against
    /// whether the operation is previewed.
    pub(super) fn option_faults(&self) -> Vec<String> {
        let options = names(self.options);
        let admission = names(self.admission);
        let reserved = RESERVED_OPTIONS.iter();
        let mut faults: Vec<String> = options
            .iter()
            .chain(&admission)
            .filter(|name| reserved.clone().any(|own| own == name))
            .map(|name| format!("{}: the option {name} is the host's own", self.command))
            .chain(
                options
                    .iter()
                    .filter(|name| admission.contains(name))
                    .map(|name| {
                        format!(
                            "{}: {name} is both an option and an admission",
                            self.command
                        )
                    }),
            )
            .collect();
        let apply = options.iter().any(|name| name == "apply");
        let previewed = self.properties.is_previewed();
        let wrong = match (apply, previewed) {
            (true, false) => Some("--apply is there, and the operation is not previewed"),
            (false, true) => Some("--apply is missing, and the operation is previewed"),
            _ => None,
        };
        faults.extend(wrong.map(|fault| format!("{}: {fault}", self.command)));
        faults
    }

    /// Its command, below the name of the tool, with its options and then its admission.
    pub(super) fn leaf(&self, word: &'static str) -> Command {
        self.with_form((self.admission)((self.options)(Command::new(word))))
            .about(self.question)
            .long_about(None)
    }

    /// `command` with `--form`, when the operation declares a protocol form.
    pub(super) fn with_form(&self, command: Command) -> Command {
        if !self.protocol {
            return command;
        }
        command.arg(
            clap::Arg::new(FORM)
                .long(FORM)
                .value_parser([PROTOCOL])
                .help("Print a complete answer as the document of the outside protocol that this operation answers, and nothing else; any other ending prints nothing on standard output and its outcome as JSON on standard error"),
        )
    }
}

/// The words that the host answers for every tool, which no operation may take.
pub(super) const RESERVED_WORDS: [&str; 3] = [surface::DESCRIBE, "serve", "help"];

/// The options that the host reads for every tool, which no operation may declare.
/// `allow-changes` is the option of `serve` in the `mcp` module, which takes every admission beside it.
const RESERVED_OPTIONS: [&str; 7] = [
    crate::JSON,
    FORM,
    "request",
    "contract",
    "help",
    "version",
    "allow-changes",
];

/// The option of the host that chooses the protocol form of an operation that declares one.
pub(super) const FORM: &str = "form";

/// The one value of `--form`: text and JSON are chosen as before, by `--json` or its absence.
const PROTOCOL: &str = "protocol";

/// The names of the options that `augment` adds: each id, and each long name that differs.
pub(super) fn names(augment: fn(Command) -> Command) -> Vec<String> {
    let command = augment(Command::new("options"));
    let mut names: Vec<String> = command
        .get_arguments()
        .flat_map(|option| {
            let id = option.get_id().as_str().to_owned();
            let long = option.get_long().map(str::to_owned);
            std::iter::once(id).chain(long)
        })
        .collect();
    names.sort();
    names.dedup();
    names
}

/// Whether two options answer to one name: the same id, or the same long name.
pub(super) fn shares_a_name(one: &clap::Arg, other: &clap::Arg) -> bool {
    one.get_id() == other.get_id()
        || one
            .get_long()
            .is_some_and(|long| other.get_long() == Some(long))
}

/// Whether two options are declared alike, so that one value serves both: the same names, the
/// same action and type of value, and the same requiredness, defaults and number of values.
pub(super) fn alike(one: &clap::Arg, other: &clap::Arg) -> bool {
    let declaration = |arg: &clap::Arg| {
        (
            (
                arg.get_id().clone(),
                arg.get_long().map(str::to_owned),
                arg.get_short(),
            ),
            format!("{:?}", arg.get_action()),
            arg.get_value_parser().type_id(),
            arg.is_required_set(),
            arg.get_default_values().to_vec(),
            arg.get_num_args(),
        )
    };
    declaration(one) == declaration(other)
}
