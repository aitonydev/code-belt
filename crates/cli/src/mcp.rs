//! `<tool> serve`: the operations of a tool over JSON-RPC 2.0 and the tool-server protocol (MCP),
//! made from the same bindings as its command line.
//!
//! A tool on the shared facade passes its [`crate::Executable`] to [`run`], which answers
//! `serve` and gives every other call to the command line. A tool that has not moved registers
//! its operations on [`Served`] and starts in [`run_serving`]. This crate holds no rule of any one
//! tool; it reads the process's standard input and writes its standard output.

mod serve;

pub use serve::{Served, run, run_serving};
