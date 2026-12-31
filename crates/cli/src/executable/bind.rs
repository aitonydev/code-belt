use std::any::TypeId;

use ait_core::Operation;
use clap::{ArgMatches, Args, Command, FromArgMatches};

use super::adapter::{CliAdapter, OutcomeOf};
use super::binding::{Binding, FORM, Given, Unread};
use crate::call::Call;
use crate::cancellation::Cancellation;
use crate::conclusion::Conclusion;
use crate::request::{self};

/// What a call that never reached its operation leaves behind.
pub(super) fn ended_unread(unread: Unread, command: &mut Command) -> Conclusion {
    match unread {
        Unread::Command(error) => crate::conclusion::refuse(&error.format(command)),
        Unread::Concluded(conclusion) => conclusion,
        Unread::Served(detail) => Conclusion { stdout: String::new(), stderr: detail, exit: ait_core::PROTOCOL_ERROR_EXIT },
    }
}

/// The binding of `A`, under the command and the question of its operation.
pub(super) fn binding<'t, A: CliAdapter + 't>(
    handler: impl Fn(&Cancellation, &A::Request, &A::Context) -> OutcomeOf<A::Request> + 't,
) -> Binding<'t> {
    let command = <A::Request as Operation>::COMMAND;
    let invoke = move |given: Given<'_>, admitted: &ArgMatches, call: &Call| {
        let request: A::Request = match given {
            Given::Options(matches) => A::Options::from_arg_matches(matches)
                .and_then(A::request)
                .map_err(Unread::Command)?,
            Given::Text(text) => request::parse_request(call.json, text).map_err(Unread::Concluded)?,
            Given::Served(params) => serde_json::from_value(params).map_err(|error| Unread::Served(error.to_string()))?,
        };
        let admission = A::Admission::from_arg_matches(admitted).map_err(Unread::Command)?;
        // A served call, and a command with no `--form`, have no such option in their matches.
        let chosen = admitted
            .try_get_one::<String>(FORM)
            .ok()
            .flatten()
            .is_some();
        if chosen && call.json {
            return Err(Unread::Command(clap::Error::raw(
                clap::error::ErrorKind::ArgumentConflict,
                "--form protocol and --json are two forms of one answer: give one\n",
            )));
        }
        Ok(call.guarded(command, || {
            let outcome = match A::admit(admission) {
                Ok(context) => handler(call.cancelled(), &request, &context),
                Err(unadmitted) => unadmitted.outcome(),
            };
            match A::PROTOCOL.filter(|_| chosen) {
                Some(document) => Call::settle_protocol(&outcome, document),
                None => call.settle_expecting(
                    &outcome,
                    |answer| A::expected(answer) != Some(false),
                    A::text,
                ),
            }
        }))
    };
    Binding {
        command,
        key: <A::Request as Operation>::KEY,
        question: <A::Request as Operation>::QUESTION,
        request: TypeId::of::<A::Request>(),
        request_name: std::any::type_name::<A::Request>(),
        properties: <A::Request as Operation>::PROPERTIES,
        options: A::Options::augment_args,
        admission: A::Admission::augment_args,
        admission_type: TypeId::of::<A::Admission>(),
        protocol: A::PROTOCOL.is_some(),
        served: A::SERVED,
        invoke: Box::new(invoke),
    }
}

/// `parent` with the command of `bound` under `words`, and a noun for each word above it.
pub(super) fn graft(parent: Command, words: &[&'static str], bound: &Binding<'_>) -> Command {
    match words {
        [] => parent,
        [last] => parent.subcommand(bound.leaf(last)),
        [noun, below @ ..] if parent.find_subcommand(noun).is_some() => {
            parent.mut_subcommand(noun, |found| graft(found, below, bound))
        }
        [noun, below @ ..] => parent.subcommand(graft(
            Command::new(*noun)
                .about(format!("The operations of {noun}"))
                .subcommand_required(true)
                .arg_required_else_help(true),
            below,
            bound,
        )),
    }
}
