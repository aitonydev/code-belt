//! What the record of one question means: a verdict for every occurrence, and the outcome.
//!
//! Nothing here asks anybody. `provider` records what the language server said about each
//! occurrence, and this module decides from that record alone. So each rule of a verdict has a
//! test with no server, and nothing else in the crate builds an answer.
pub(crate) mod chain;
pub(crate) mod closure;
mod consideration;
mod placing;
mod refs_answer;
mod second_method;
mod unused;
mod verdict;

pub(crate) mod uses;

#[cfg(test)]
mod tests;

pub(crate) use placing::no_verdict;
use placing::reference;
use refs_answer::LIMITS;
use unused::in_reading_order;

pub(crate) use refs_answer::{
    is_erased, reconcile, refs, with_compiler_registrations, with_consideration, with_framework_uses, with_gaps, with_limits,
    with_runnables,
};
pub(crate) use second_method::{DeadCode, Entry, Hidden, Owner, Qualification, Second, Verdict, owner};
#[cfg(test)]
pub(crate) use unused::summarized;
pub(crate) use unused::{Declared, Dependencies, EvidenceOutcome, unused};
pub(crate) use verdict::{Definition, Examined, Said, Target};
