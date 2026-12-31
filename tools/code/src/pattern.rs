//! Structural matching: one pattern against every file of its language in one scope. Each match
//! is admitted once, with its span and its captures, and the search answer and a rewrite plan are
//! both built from those admitted matches.

mod admit;
mod admitted;
mod engine;
mod grammar;
mod imports;
mod place;
mod semantic;

pub(crate) use admit::{MatchEnding, admit_matches, admit_texts, origin, read_texts};
pub(crate) use admitted::{AdmittedCapture, AdmittedMatch, AdmittedMatches};
pub(crate) use engine::{NativeEdits, native_rule_edits, parses_cleanly};
pub(crate) use grammar::{Grammar, Structure};
pub(crate) use place::position as position_of;
pub(crate) use semantic::uses_declaration_modules;
