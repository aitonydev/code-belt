//! `change batch`: many edits in one call, planned together.
//!
//! Every edit is resolved against the bytes of the files as they were read before any write. Edits
//! that overlap are refused, and one refusal names every edit that cannot be made, each by its
//! position in the list, so one more call can fix all of them. The plan, the digest check, the
//! publish, the receipt, the recovery and the check of each language are those of every change.

use std::num::NonZeroU32;

use ait_core::{Effect, Effected, Operation, Outcome, OutcomeKind, Properties};
use serde::{Deserialize, Serialize};
use specta::Type;

use super::plan::ChangePlan;
use super::settle::{ChangeDone, ChangeGap};
use crate::model::{LineText, Refusal, Selector, Span, WorkspacePath};

/// The most bytes that the block form of a batch holds on the command line, 4 MiB.
pub const BATCH_MAX_BYTES: usize = 4 << 20;

/// One edit of a batch. A later unit adds rename, move and pattern rewrite as further kinds.
#[derive(Clone, Debug, Deserialize, Eq, Hash, PartialEq, Serialize, Type)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum BatchEdit {
    /// Replaces an exact text of a file, of any language or none, at each of its places. The text
    /// must be there exactly `count` times, once when left out. An empty new text removes whole
    /// lines with their line ends. A file with CRLF line ends reads both texts with CRLF.
    Swap {
        file: WorkspacePath,
        old: String,
        new: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[specta(type = Option<ait_core::PositiveU32>)]
        count: Option<NonZeroU32>,
    },
    /// Replaces one declaration, as `change replace` does.
    Replace { target: Selector, text: String },
    /// Puts text on lines of its own before a declaration and its doc comment, at its indent.
    InsertBefore { target: Selector, text: String },
    /// Puts text on lines of its own after a declaration, at its indent.
    InsertAfter { target: Selector, text: String },
    /// Creates a file that does not exist, with the folders it needs.
    Create {
        file: WorkspacePath,
        contents: String,
    },
    /// Deletes a file that the live `can-delete` answer says nothing depends on.
    Delete { file: WorkspacePath },
}

/// Asks for many edits in one call. Nothing is written when one of them cannot be made.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ChangeBatch {
    /// The edits, in any order of files. A refusal names each by its position here, from 1.
    pub edits: Vec<BatchEdit>,
    /// Write the edits and verify them. Without it the answer is the plan, and nothing is written.
    #[serde(default)]
    pub apply: bool,
    /// Make the edits that fit and report each other one as a gap, in place of refusing the whole
    /// batch.
    #[serde(default)]
    pub partial: bool,
}

/// What a batch does to one file.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum BatchChange {
    Edited,
    Created,
    Deleted,
}

/// One file that a batch changes, with the lines it adds and removes.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BatchFile {
    pub file: WorkspacePath,
    pub change: BatchChange,
    /// The lines that the file gains, as a line diff counts them.
    pub added: u32,
    /// The lines that the file loses.
    pub removed: u32,
    /// Whether the check of a compiler reads the file. A file that none reads is verified only by
    /// reading its bytes back.
    pub compiled: bool,
}

/// The plan of a batch: its files, and the change that writes them.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BatchPlan {
    pub files: Vec<BatchFile>,
    pub change: ChangePlan,
}

/// A batch that was applied: its files, and how the change settled.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BatchDone {
    pub files: Vec<BatchFile>,
    pub change: ChangeDone,
}

/// One edit of a batch that cannot be made, with why.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BadEdit {
    /// The position of the edit in the request, from 1.
    #[specta(type = ait_core::PositiveU32)]
    pub edit: NonZeroU32,
    pub fault: EditFault,
}

/// The first line where the closest text of a file parts from an old text that is not in it.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DifferingLine {
    #[specta(type = ait_core::PositiveU32)]
    pub line: NonZeroU32,
    /// The line as the file has it. Left out when the file ends before it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<LineText>,
}

/// Why one edit of a batch cannot be made.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize, thiserror::Error)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum EditFault {
    /// The old text is nowhere in the file. `differs` is there when most of its lines stand
    /// together somewhere in the file.
    #[error("the old text is not in {file}{}", closest_words(.differs.as_ref()))]
    NotFound {
        file: WorkspacePath,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        differs: Option<DifferingLine>,
    },
    /// The old text is in the file another number of times than the edit expects. `lines` holds
    /// the line where each one starts.
    #[error(
        "the old text is in {file} {}, at {} {}, and the edit expects {expected}",
        times(.lines.len()),
        if .lines.len() == 1 { "line" } else { "lines" },
        joined(.lines)
    )]
    Found {
        file: WorkspacePath,
        #[specta(type = ait_core::PositiveU32)]
        expected: NonZeroU32,
        #[specta(type = Vec<ait_core::PositiveU32>)]
        lines: Vec<NonZeroU32>,
    },
    /// The name has several declarations in its file, so the edit needs a line.
    #[error(
        "the name has {} declarations, at lines {}, so add `line=N`",
        .declarations.len(),
        first_lines(.declarations)
    )]
    Ambiguous { declarations: Vec<Span> },
    /// The edit shares bytes, or its file, with an earlier edit.
    #[error("it overlaps edit {with}")]
    Overlaps {
        #[specta(type = ait_core::PositiveU32)]
        with: NonZeroU32,
    },
    /// The file would not parse with the edits of the batch in it.
    #[error("{file} would not parse with it")]
    NotParsed { file: WorkspacePath },
    /// Another reason, in words: a file that cannot be read or written, a declaration that the file
    /// does not have, a delete that `can-delete` does not allow.
    #[error("{reason}")]
    Refused { reason: String },
}

/// How one `change batch` ends. A verified batch is `Answered`. An applied batch that was not fully
/// written or verified is `Incomplete`, and its value keeps the edits and their receipt.
pub type ChangeBatchOutcome = Outcome<Effected<BatchPlan, BatchDone>, ChangeGap, Refusal>;

impl Operation for ChangeBatch {
    const KEY: &'static str = "change-batch";
    const COMMAND: &'static str = "code-belt change batch";
    const QUESTION: &'static str = "Make many edits in one call; one that cannot be planned stops them all: swap exact text in any file, replace or insert next to a declaration, create or delete a file; plan them, or apply and verify them.";
    // Destructive: files change. Not idempotent: a second apply finds other bytes and is refused.
    // Previewed: the plan is the default.
    const PROPERTIES: Properties = Properties::of(Effect::LocalWrite).destructive().previewed();
    const ENDINGS: &'static [OutcomeKind] = super::WRITE_ENDINGS;
    type Answer = Effected<BatchPlan, BatchDone>;
    type Gap = ChangeGap;
    type Refusal = Refusal;
}

/// The text of one bad edit, as a refusal prints it.
impl std::fmt::Display for BadEdit {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(out, "edit {}: {}", self.edit, self.fault)
    }
}

fn closest_words(differs: Option<&DifferingLine>) -> String {
    differs.map_or_default(|at| match &at.text {
        Some(text) => format!(
            "; the closest text first differs at line {}, which reads: {}",
            at.line,
            text.as_str()
        ),
        None => format!(
            "; the closest text runs past the end of the file, before line {}",
            at.line
        ),
    })
}

fn first_lines(declarations: &[Span]) -> String {
    let lines: Vec<NonZeroU32> = declarations.iter().map(|span| span.start().line).collect();
    joined(&lines)
}

fn times(count: usize) -> String {
    match count {
        1 => "once".to_owned(),
        2 => "twice".to_owned(),
        count => format!("{count} times"),
    }
}

fn joined<T: std::fmt::Display>(items: &[T]) -> String {
    let items: Vec<String> = items.iter().map(ToString::to_string).collect();
    items.join(", ")
}
