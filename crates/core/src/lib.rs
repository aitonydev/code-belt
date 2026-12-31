//! What every tool shares, as pure values: the outcome of an operation call with its coverage,
//! the exit code of each ending, the declaration of an operation, and the text of the generated
//! contract files of a tool. Time (`time`) and redaction (`redact`) are modules of it.
//!
//! This crate holds no rule of any one tool, it depends on no tool, and importing it has no
//! effect. A contract may depend on it, and on no other crate of this
//! workspace.
//! A type joins this crate when a second tool uses it, and not before.

#[cfg(feature = "export")]
mod catalog;
mod contract;
#[cfg(feature = "export")]
mod decimal_pattern;
mod description;
mod exit;
mod operation;
mod outcome;
#[cfg(feature = "export")]
mod projection;
mod protocol;
mod refinement;
#[cfg(feature = "export")]
mod rpc;
mod wire;

pub mod program;
pub mod redact;
pub mod time;

pub use contract::{Contract, ContractBuilder};
pub use description::{Description, HostKind, HostOptionEntry, OperationEntry, ReadingEntry};
pub use exit::{CLIENT_FAILURE_EXIT, EXPECTATION_NOT_MET_EXIT, PROTOCOL_ERROR_EXIT, exit_code};
pub use operation::{Effect, Effected, HostOption, HostValue, Operation, Properties, declaration_faults};
pub use outcome::{Missing, Outcome, OutcomeKind, Partial, Whole};
pub use protocol::{ProtocolError, ProtocolErrorReason, ProtocolVersion, WireReply, WireResult};
pub use refinement::{Refinement, Rule};

pub use wire::decimal::{deserialize as deserialize_decimal, serialize as serialize_decimal};
pub use wire::json_text::{deserialize as deserialize_json_text, serialize as serialize_json_text};
pub use wire::optional_decimal::{deserialize as deserialize_optional_decimal, serialize as serialize_optional_decimal};
pub use wire::safe::{deserialize as deserialize_safe, serialize as serialize_safe};
pub use wire::settings::{deserialize as deserialize_settings, serialize as serialize_settings};
pub use wire::{
    DecimalI64, DecimalSize, DecimalU64, DecimalU128, FiniteNumber, JsonText, MAX_SAFE_INTEGER, PositiveSafeU64, PositiveU8,
    PositiveU32, SafeU64, SettingsJson, SettingsNumber,
};
