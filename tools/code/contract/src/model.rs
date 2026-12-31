//! The values that operations of Code Belt share.
//!
//! A field whose type is an object of this contract has no description of its own: the words are
//! in the type, or in the description of the value that holds the field. The TypeScript generator
//! makes a second type with a made-up name for a described field of that kind, and the gate of the
//! generated types refuses such a name.

mod availability;
mod basis;
mod declaration;
mod evidence;
mod gap;
mod gap_display;
mod gap_impl;
mod git;
mod language;
mod line_text;
mod refine;
mod refusal;
mod role;
mod symbol;
mod usage;
mod verdict;
mod workspace;

pub use availability::*;
pub use basis::*;
pub use declaration::*;
pub use evidence::*;
pub use gap::*;
pub use git::*;
pub use language::*;
pub use line_text::*;
pub(crate) use refine::{refine, refine_evidence};
pub use refusal::*;
pub use role::*;
pub use symbol::*;
pub use usage::*;
pub use verdict::*;
pub use workspace::*;
