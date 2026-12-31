//! `ask`: several read questions in one call, each answered as its command line answers it.
//!
//! A part holds what the command prints rather than a typed outcome: a caller that wants one typed
//! outcome asks that operation itself, over one served connection.
use std::num::NonZeroU32;

use ait_core::{Operation, Outcome, OutcomeKind, Properties};
use serde::{Deserialize, Serialize};
use specta::Type;

/// The most questions that one request may hold.
pub const MAX_QUESTIONS: usize = 32;

/// The most bytes of questions that standard input may hold.
pub const ASK_MAX_BYTES: usize = 64 << 10;

/// Asks several read questions, each the words of one `code-belt` command, and answers them in order.
/// A question that ends without a complete answer never stops the next one.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Ask {
    pub questions: Vec<Vec<String>>,
}

/// One part for each question, in the order of the request.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AskAnswer {
    pub parts: Vec<AskPart>,
}

/// One question with what its command prints: its text, or its outcome in the wire form when the
/// whole call is asked for JSON.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AskPart {
    pub words: Vec<String>,
    pub output: String,
}

/// A question without a complete answer, by its position in the request, from 1.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AskGap {
    #[specta(type = ait_core::PositiveU32)]
    pub question: NonZeroU32,
}

/// The request that is refused as a whole, before any question is asked.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize, thiserror::Error)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum AskRefusal {
    #[error("there is no question: give one `code-belt` command on each line of standard input")]
    NoQuestions {},
    #[error("one call asks at most {MAX_QUESTIONS} questions")]
    TooManyQuestions {},
    #[error("the questions could not be read: {reason}")]
    NotRead { reason: String },
}

/// How one `ask` ends. It is `Answered` when every question is.
pub type AskOutcome = Outcome<AskAnswer, AskGap, AskRefusal>;

impl Operation for Ask {
    const KEY: &'static str = "ask";
    const COMMAND: &'static str = "code-belt ask";
    const QUESTION: &'static str = "What are the answers to several read questions, asked in one call?";
    const PROPERTIES: Properties = Properties::READ;
    const ENDINGS: &'static [OutcomeKind] = &OutcomeKind::ALL;
    const INCOMPLETE_PART_ENDINGS: &'static [OutcomeKind] = &[
        OutcomeKind::Refused,
        OutcomeKind::Unavailable,
        OutcomeKind::Cancelled,
    ];
    type Answer = AskAnswer;
    type Gap = AskGap;
    type Refusal = AskRefusal;
}
