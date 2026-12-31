//! The text of an outcome, for a person or an agent who reads it once and decides.
//!
//! The first line says how the call ended and gives
//! the sizes. Every list is printed under its own heading: a reference and an occurrence that
//! is no reference never stand in one list. An evidence gap is printed as a sentence. The scope
//! is printed as it was asked, with what a default filled. Every number is the population or
//! the length of a list of the same outcome, so the text and the JSON cannot disagree.

use std::path::Path;

use code_contract::Refs;

mod actions;
mod ask;
mod batch;
mod chain;
mod change;
mod closing;
mod edits;
mod evidence;
mod lines;
mod places;
mod probe;
mod reach;
mod refs;
mod replace;
mod rewrite;
mod roles;
mod sessions;
mod setup;
mod unused;
mod uses;
mod verdict;

pub(crate) use closing::next;
mod many;
pub(crate) use actions::change_action_list;
pub(crate) use ask::ask;
pub(crate) use batch::change_batch;
pub(crate) use change::{change_apply, change_effect, change_recover};
pub(crate) use evidence::{can_delete_file, format_evidence};
pub(crate) use lines::{gap_lines, line, section, without_answer};
pub(crate) use many::can_delete_many;
pub(crate) use probe::probe;
pub(crate) use reach::reach;
pub(crate) use refs::refs;
pub(crate) use replace::change_replace;
pub(crate) use rewrite::change_rewrite;
pub(crate) use roles::{ROLES, role_word};
pub(crate) use sessions::{session_status, session_stop};
pub(crate) use setup::{installed, setup};
pub(crate) use unused::unused;
pub(crate) use uses::uses;
pub(crate) use verdict::can_delete;

/// What was asked: the request, and the workspace folder with what a default filled.
pub(crate) struct Asked<'a> {
    pub workspace: &'a Path,
    pub request: &'a Refs,
}

#[cfg(test)]
#[path = "text/tests.rs"]
mod tests;
