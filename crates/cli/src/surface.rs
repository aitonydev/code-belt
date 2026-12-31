//! What the host knows of a tool beyond its command line: the operation list of its contract,
//! its build, the commands that are second readings of an operation, and what this machine lacks
//! for each operation.
//!
//! The host reads the operation list that the contract crate generates, so `describe`, the help
//! sentences and the endings that a call may reach come from the one declaration of each
//! operation, and `describe --json` holds the very list of `generated/operations.json`.

mod describe;
mod faults;
mod model;
mod tool;

pub use faults::surface_faults;
pub use tool::Tool;

/// The word of the command that the host answers for every tool.
pub(crate) const DESCRIBE: &str = "describe";
