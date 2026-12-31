//! The parts of the command line: the words it reads, the wrappers that read its options, the
//! questions it answers, and the serving of its answers. `lib.rs` runs them.

mod asking;
mod batch_form;
mod changes;
mod commands;
mod expectation;
mod find_args;
mod grammar;
mod matching_words;
mod parse;
mod questions;
mod reach;
mod runtime;
mod serving;
mod show_request;
mod spoken;
mod stdin_text;

pub(crate) use commands::call;
pub(crate) use grammar::{Arguments, Change, Declared, Folder, Operation, Workspace};
#[cfg(test)]
pub(crate) use parse::{span, symbol};
pub(crate) use questions::{reply, settle_find, settle_probe, settle_reach, settle_show, settle_unused, settle_uses};
pub(crate) use serving::{answers, keeper, served, tool};
