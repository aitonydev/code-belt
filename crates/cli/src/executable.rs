//! The shared facade of an executable: each operation of a tool's contract is bound once, and the
//! host derives the command line, `--request -`, `describe`, help, the exit table and the check
//! of the whole definition from those bindings, and the `mcp` module derives `serve` from the same ones
//! through [`Executable::served`].
//!
//! A tool writes one [`CliAdapter`] for each operation: the clap options that build its request,
//! the clap admission that names what the request cannot grant (a provider, a root), the function
//! that admits it, and optionally the text of an outcome and the expectation of an answer. Its
//! `main` is one chain:
//!
//! ```text
//! Executable::new(system_one_contract::generated::contract, ait_cli::build!())
//!     .about("…")
//!     .request_limit(REQUEST_BYTES)
//!     .bind::<ConditionCli>(condition)
//! ```
//!
//! and `run` answers its command line; a tool that also serves passes the chain to
//! `ait_cli::mcp::run`.
//!
//! Every path to an operation takes the same steps: decode the request (from the options, from at
//! most `request_limit` bytes of JSON on standard input, or from a served call), admit with the
//! same `admit`, call the one handler, and settle its typed outcome. The handler returns an
//! outcome, never an exit code: the host settles it, and an adapter's text or expectation cannot
//! change its ending. A definition that is not sound ([`Executable::faults`]) runs nothing, in
//! every build, and ends 4.

mod adapter;
mod admissions;
mod bind;
mod binding;
mod call;
mod check;
mod command;
mod definition;
mod served;

pub use adapter::{CliAdapter, OutcomeOf, Unadmitted};
pub use definition::Executable;
pub use served::ServedOperation;

#[cfg(test)]
#[path = "executable_tests/mod.rs"]
mod tests;
