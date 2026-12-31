use ait_core::{Contract, ContractBuilder, Operation, OutcomeKind, Properties};
use clap::Args;
use serde::Deserialize;
use specta::Type;

/// A question with a name.
#[derive(Debug, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub(super) struct Look {
    pub(super) name: String,
}

impl Operation for Look {
    const KEY: &'static str = "look";
    const COMMAND: &'static str = "example look";
    const QUESTION: &'static str = "Which records carry this name?";
    const PROPERTIES: Properties = Properties::READ;
    const ENDINGS: &'static [OutcomeKind] = &[
        OutcomeKind::Answered,
        OutcomeKind::Refused,
        OutcomeKind::Unavailable,
    ];
    type Answer = Vec<String>;
    type Gap = String;
    type Refusal = String;
}

/// A question below a noun.
#[derive(Debug, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub(super) struct Sessions {
    pub(super) harness: String,
}

impl Operation for Sessions {
    const KEY: &'static str = "query-sessions";
    const COMMAND: &'static str = "example query sessions";
    const QUESTION: &'static str = "Which sessions exist in a scope?";
    const PROPERTIES: Properties = Properties::READ;
    const ENDINGS: &'static [OutcomeKind] = &[OutcomeKind::Answered];
    type Answer = u32;
    type Gap = String;
    type Refusal = String;
}

/// A request of another type that claims the key and the command of `Look`.
#[derive(Debug, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub(super) struct LookAlike {
    pub(super) name: String,
}

impl Operation for LookAlike {
    const KEY: &'static str = Look::KEY;
    const COMMAND: &'static str = Look::COMMAND;
    const QUESTION: &'static str = Look::QUESTION;
    const PROPERTIES: Properties = Properties::READ;
    const ENDINGS: &'static [OutcomeKind] = Look::ENDINGS;
    type Answer = Vec<String>;
    type Gap = String;
    type Refusal = String;
}

pub(super) fn builder() -> ContractBuilder {
    ContractBuilder::new("example", "Example", "example-contract")
        .op::<Look>()
        .op::<Sessions>()
}

pub(super) fn contract() -> Contract {
    builder().build()
}

#[derive(Args)]
pub(super) struct LookOptions {
    /// The name to look for.
    #[arg(long)]
    pub(super) name: String,
}

/// The root that a caller admits; no request carries it.
#[derive(Args)]
pub(super) struct Root {
    /// Look under this root. Left out: none is admitted, and the call is unavailable.
    #[arg(long)]
    pub(super) root: Option<String>,
}

#[derive(Args)]
pub(super) struct SessionsOptions {
    /// Read the sessions of this agent tool only.
    #[arg(long)]
    pub(super) harness: String,
}

/// No admission: nothing beyond the request.
#[derive(Args)]
pub(super) struct Nothing {}

pub(super) const LIMIT: usize = 96;
