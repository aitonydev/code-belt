//! The shared facade, without starting a process: the command line derived from the bindings,
//! one admission on both paths, the bound on standard input, settling, and each fault of a
//! definition. Standard input is bytes in memory.

mod cli;
mod commandline;
mod definition_faults;
mod faults;
mod form;
mod protocol;
mod protocol_answers;
mod protocol_endings;
mod request_limits;
mod requests;
mod rooted;
mod serve;
mod support;
