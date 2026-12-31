//! The frame of an executable: arguments in, text or JSON out, the exit code, and cancellation
//! on a signal.
//!
//! Every tool of this repository starts here. So every tool has one grammar, reads `--json` the
//! same way, ends with the same exit codes, and stops on the same signals. A tool on the shared
//! facade binds each operation of its contract once on [`Executable`], with one [`CliAdapter`]
//! whose options are a clap `Args` type, and the host composes the command line from the
//! bindings. A tool that has not moved yet declares its
//! operations and their options as one clap type and starts in [`run`] or [`run_answering`].
//! `serve`, JSON-RPC and MCP from the same bindings, is the `mcp` module's: it reads
//! an [`Executable`] through [`Executable::served`]. This crate holds no rule of any one tool. A contract
//! crate never depends on it, because it has effects. The one read of the wall clock is
//! `ait_process::clock::wall_clock`.

/// The option of the frame that chooses JSON output. No tool declares an option with this name.
const JSON: &str = "json";

mod call;
mod cancellation;
mod conclusion;
mod dispatch;
mod frame;
mod grammar;
pub mod mcp;
mod settled;
mod stream;
mod surface;
mod version;

pub use call::Call;
pub use cancellation::Cancellation;
pub use conclusion::count_noun;
pub use dispatch::{clap_ending, run};
pub use grammar::{commands, grammar_faults};
pub use settled::{Apply, Settled};

mod request;
pub use request::{Answer, answer, run_answering};

mod executable;
pub use executable::{CliAdapter, Executable, OutcomeOf, ServedOperation, Unadmitted};
pub use surface::{Tool, surface_faults};
pub use version::{Build, stamp};

#[cfg(test)]
mod tests;
