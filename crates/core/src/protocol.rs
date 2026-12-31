//! The host-owned per-call agreement. Specta describes these values; it is no transport.
use serde::{Deserialize, Serialize};
use specta::Type;

/// The version of the host's request/reply agreement.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, Type)]
pub enum ProtocolVersion {
    /// The first per-call agreement, checked before request admission.
    #[serde(rename = "ait.contract/1")]
    V1,
}

/// Why the host did not admit a request.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ProtocolErrorReason {
    /// The input is not JSON.
    MalformedRequest,
    /// A request field is missing, unknown or refused.
    NotARequestOfThisOperation,
    /// Standard input could not be read.
    UnreadableInput,
    /// The command answers no request.
    TakesNoRequest,
    /// The request exceeds the executable's bound.
    RequestTooLarge,
    /// The caller and the bound native operation do not have the same contract.
    ContractMismatch,
}

/// A refusal of the host, before the operation can run.
#[derive(Debug, Deserialize, Serialize, Type)]
#[serde(tag = "kind", deny_unknown_fields)]
pub enum ProtocolError {
    /// The request did not reach its operation.
    #[serde(rename = "protocol_error")]
    Unadmitted {
        /// Why admission stopped.
        reason: ProtocolErrorReason,
        /// The host's diagnostic.
        detail: String,
    },
}

/// A native operation's outcome or the host's refusal.
#[derive(Debug, Deserialize, Serialize, Type)]
#[serde(untagged)]
#[specta(inline)]
pub enum WireResult<T> {
    /// The operation ended.
    Outcome(T),
    /// The host refused the call.
    ProtocolError(ProtocolError),
}

/// The same process that checks the agreement writes this reply with its own identity.
#[derive(Debug, Deserialize, Serialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[specta(inline)]
pub struct WireReply<T> {
    /// The agreement version.
    pub protocol: ProtocolVersion,
    /// The identity of the responding native contract.
    pub contract: String,
    /// The operation's outcome or the host's refusal.
    pub result: WireResult<T>,
}
