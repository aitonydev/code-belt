//! One typed call of an AIT tool: the arguments and standard input that carry a request, and the
//! check that a reply answers under the contract identity that the caller expects.
//!
//! The caller runs the child (`NativeRunner`), owns its bounds, and takes the identity from the
//! producer's contract (`ait_core::Contract::identity`), so no consumer spells a flag or decodes
//! an envelope by hand.
use ait_core::{HostOption, Operation, ProtocolError, ProtocolErrorReason, WireReply, WireResult};
use serde::{Serialize, de::DeserializeOwned};

/// What a tool is started with for one request: the words after its program name, and its
/// standard input.
#[derive(Debug, Eq, PartialEq)]
pub struct Invocation {
    pub arguments: Vec<String>,
    pub input: Vec<u8>,
}

/// Why a typed call did not give an outcome.
#[derive(Debug, thiserror::Error)]
pub enum ToolCallError {
    #[error("the request cannot be written: {0}")]
    Request(#[source] serde_json::Error),
    #[error("{tool} did not return a typed contract reply: {source}")]
    Reply {
        tool: String,
        #[source]
        source: serde_json::Error,
    },
    #[error("{tool} replied with a different contract identity")]
    Identity { tool: String },
    #[error("operation {command} declares no option --{option} that takes {value:?}")]
    HostOption {
        command: &'static str,
        option: &'static str,
        value: String,
    },
    #[error("{tool} did not admit the typed request: {reason:?}")]
    NotAdmitted {
        tool: String,
        reason: ProtocolErrorReason,
    },
}

impl Invocation {
    /// The request of operation `O`, to be answered under `identity`: the command's words, the
    /// request on standard input, JSON, and the identity that the tool must agree to before it
    /// reads the input.
    pub fn new<O: Operation + Serialize>(request: &O, identity: &str) -> Result<Self, ToolCallError> {
        let mut arguments: Vec<String> = O::COMMAND
            .split_ascii_whitespace()
            .skip(1)
            .map(str::to_owned)
            .collect();
        arguments.extend(["--request", "-", "--json", "--contract", identity].map(str::to_owned));
        let input = serde_json::to_vec(request).map_err(ToolCallError::Request)?;
        Ok(Self { arguments, input })
    }

    /// Adds `--option value`, which operation `O` must declare and whose kind must admit `value`.
    /// The option is the provider's own configuration beside the request, never a field of it.
    pub fn with_option<O: Operation>(mut self, option: &HostOption, value: &str) -> Result<Self, ToolCallError> {
        if !O::HOST_OPTIONS.contains(option) || !option.admits(value) {
            return Err(ToolCallError::HostOption { command: O::COMMAND, option: option.name, value: value.to_owned() });
        }
        self.arguments
            .extend([format!("--{}", option.name), value.to_owned()]);
        Ok(self)
    }
}

/// The outcome in a reply from `tool`, which must carry `identity` and no protocol refusal.
pub fn decode<T: DeserializeOwned>(bytes: &[u8], tool: &str, identity: &str) -> Result<T, ToolCallError> {
    let reply: WireReply<T> =
        serde_json::from_slice(bytes).map_err(|source| ToolCallError::Reply { tool: tool.to_owned(), source })?;
    if reply.contract != identity {
        return Err(ToolCallError::Identity { tool: tool.to_owned() });
    }
    match reply.result {
        WireResult::Outcome(outcome) => Ok(outcome),
        WireResult::ProtocolError(ProtocolError::Unadmitted { reason, .. }) => {
            Err(ToolCallError::NotAdmitted { tool: tool.to_owned(), reason })
        }
    }
}
