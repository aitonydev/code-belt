//! The operation list as the host reads it, and the readings beside it.
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The operation list of a contract, as `generated/operations.json` holds it.
#[derive(Debug, Deserialize)]
pub(super) struct List {
    pub(super) tool: String,
    pub(super) operations: Vec<Value>,
    #[serde(default)]
    pub(super) identity: Option<String>,
    /// The section that the contract says `describe` adds, when it says one.
    #[serde(default)]
    pub(super) description: Option<DeclaredSection>,
}

/// The section of `describe` that a contract declares ([`ait_core::Contract::describes`]).
#[derive(Debug, Deserialize)]
pub(super) struct DeclaredSection {
    pub(super) section: String,
}

/// A command that asks an operation of the contract in a second way, such as `code-belt can-delete`
/// for `code-belt refs`. It has no line of its own in the operation list.
#[derive(Clone, Copy, Debug, Serialize)]
pub(super) struct Reading {
    pub(super) command: &'static str,
    pub(super) of: &'static str,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct DescriptionSection {
    pub(super) key: &'static str,
    pub(super) read: fn() -> (Value, String),
}
