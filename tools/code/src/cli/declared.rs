//! The text of `find`, of `show` and of the evidence part of `describe`. The rules are those of
//! `text`: a first line with the outcome and its sizes, one heading for each list, and every
//! number the length of a list of the same answer.
//!
//! Source text of the workspace reaches the output only through `show`'s source text, which
//! code-internal has already redacted.

mod about;
mod evidence;
mod find;
mod show;

pub(crate) use about::about;
pub(crate) use evidence::evidence;
pub(crate) use find::find;
pub(crate) use show::show;
