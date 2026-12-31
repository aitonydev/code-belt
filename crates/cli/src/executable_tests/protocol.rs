use std::num::NonZeroUsize;

use ait_core::{Contract, ContractBuilder, Missing, Operation, Outcome, OutcomeKind, Properties};
use clap::Args;
use serde::Deserialize;
use specta::Type;

use super::cli::*;
use super::support::*;
use crate::Cancellation;
use crate::executable::{CliAdapter, Executable, OutcomeOf, Unadmitted};

/// A question whose complete answer is the document of an outside protocol: the headers of an
/// MCP connection.
#[derive(Debug, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub(super) struct Headers {
    pub(super) member: String,
}

impl Operation for Headers {
    const KEY: &'static str = "headers";
    const COMMAND: &'static str = "proto headers";
    const QUESTION: &'static str = "Which headers authenticate this member?";
    const PROPERTIES: Properties = Properties::READ;
    const ENDINGS: &'static [OutcomeKind] = &[
        OutcomeKind::Answered,
        OutcomeKind::Incomplete,
        OutcomeKind::Refused,
        OutcomeKind::Unavailable,
    ];
    type Answer = String;
    type Gap = String;
    type Refusal = String;
}

#[derive(Args)]
pub(super) struct HeadersOptions {
    /// The member whose headers are asked for.
    #[arg(long)]
    pub(super) member: String,
}

pub(super) struct HeadersCli;

impl CliAdapter for HeadersCli {
    type Request = Headers;
    type Options = HeadersOptions;
    type Admission = Nothing;
    type Context = ();

    fn request(options: HeadersOptions) -> Result<Headers, clap::Error> {
        Ok(Headers { member: options.member })
    }

    fn admit(_: Nothing) -> Result<(), Unadmitted<String>> {
        Ok(())
    }

    fn text(_: &OutcomeOf<Headers>) -> String {
        "the text form".to_owned()
    }

    const PROTOCOL: Option<fn(&String) -> String> = Some(|token| format!("{{\"Authorization\":\"Bearer {token}\"}}"));

    const SERVED: bool = false;
}

/// `absent` has no token, `held` is refused, `partial` is incomplete; any other member answers.
#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "a handler takes its context by reference, and this context is ()"
)]
pub(super) fn headers(_: &Cancellation, request: &Headers, (): &()) -> OutcomeOf<Headers> {
    match request.member.as_str() {
        "absent" => {
            Outcome::Unavailable { missing: Missing { what: "a cached token".to_owned(), get_it_with: "refresh".to_owned() } }
        }
        "held" => Outcome::Refused { refusal: "held".to_owned() },
        "partial" => Outcome::settle("t-partial".to_owned(), 2, vec!["one gap".to_owned()]),
        member => Outcome::settle(format!("t-{member}"), 1, Vec::new()),
    }
}

pub(super) fn protocol_contract() -> Contract {
    ContractBuilder::new("proto", "Proto", "proto-contract")
        .op::<Headers>()
        .build()
}

pub(super) fn protocol_tool() -> Executable<'static> {
    Executable::new(protocol_contract, build())
        .about("Answers in an outside protocol")
        .request_limit(NonZeroUsize::new(LIMIT).unwrap())
        .bind::<HeadersCli>(headers)
}
