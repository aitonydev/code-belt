//! The answer of `describe --json`, as data.
//!
//! The host writes it from the same declarations that the contract files are made from, and the
//! generated TypeScript decodes it with the schema of these types, so no caller keeps a decoder of
//! its own. A tool may add one section of its own beside these fields; the contract names it
//! ([`crate::ContractBuilder::describes`]).
use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::{Effect, Missing, ProtocolVersion};

/// What a value-less choice option takes, as the operation list names it.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, Type)]
#[serde(rename_all = "kebab-case")]
pub enum HostKind {
    Integer,
    Path,
}

/// One option of the command line beside the request, as the operation list shows it: a choice
/// lists its `values`, any other option names its `kind`.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, Type)]
#[serde(deny_unknown_fields)]
pub struct HostOptionEntry {
    /// The long name of the option without its dashes.
    pub name: String,
    /// The words the option takes; empty unless it is a choice.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub values: Vec<String>,
    /// What the option takes, when it is not a choice.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<HostKind>,
}

/// One operation as the operation list of a contract shows it.
#[expect(
    clippy::struct_excessive_bools,
    reason = "the operation list writes four independent properties of an operation as four booleans, and its identity digests that form"
)]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OperationEntry {
    pub key: String,
    /// How a person calls it.
    pub command: String,
    /// The one sentence of its question.
    pub summary: String,
    pub request: String,
    pub outcome: String,
    pub reply: String,
    /// What it may change; left out for an operation added without a declaration.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effect: Option<Effect>,
    #[serde(default)]
    pub destructive: bool,
    #[serde(default)]
    pub idempotent: bool,
    #[serde(default)]
    pub open_world: bool,
    #[serde(default)]
    pub previewed: bool,
    /// The kinds of ending it may reach.
    #[serde(default)]
    pub endings: Vec<String>,
    /// Overrides of the host's default process exit codes, by ending.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    exit_codes: BTreeMap<String, Vec<u8>>,
    /// The options of the command line beside its request.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub host_options: Vec<HostOptionEntry>,
}

/// A command that asks an operation in a second way.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, Type)]
#[serde(deny_unknown_fields)]
pub struct ReadingEntry {
    pub command: String,
    /// The command of the operation it reads.
    pub of: String,
}

/// What `describe --json` answers: the operation list, the build, and what this machine lacks.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Description {
    pub tool: String,
    /// The version line: the number, the commit and the state of the tree.
    pub version: String,
    pub operations: Vec<OperationEntry>,
    pub readings: Vec<ReadingEntry>,
    /// For the key of each operation, what this machine lacks to run it.
    pub lacking: BTreeMap<String, Vec<Missing>>,
    /// The contract identity of the executable, when it serves a native contract.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub identity: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub protocol: Option<ProtocolVersion>,
}
