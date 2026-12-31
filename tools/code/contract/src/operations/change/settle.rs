//! How an applied change settles: which paths changed, whether the language check passed, and the
//! receipt that keeps prior file states. A change never restores paths on its own; recovery is
//! separate.

use serde::{Deserialize, Serialize};
use specta::Type;

use super::plan::Edit;
use crate::model::{Gap, Provider, WorkspacePath};

/// An applied change: the edits that the plan made, which paths changed, and how it verified.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ChangeDone {
    /// The edits of the plan, in the order of the plan.
    pub edits: Vec<Edit>,
    /// Planned rewrite replacements; `applied` and `unresolved` say which paths were actually written.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rewrite_counts: Vec<super::plan::RewriteCount>,
    /// Module names that a file computes when it runs, so no file is known for them. None of these
    /// files spells the moved file or its folder; a file that does is a gap instead.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub not_followed: Vec<Gap>,
    /// What still spells the old name after a rename: comments, strings, documents and files of
    /// other languages. None is edited, because only a reader can tell which of them mean the symbol.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mentions: Option<super::plan::Mentions>,
    /// The paths Code Belt changed, in effect order. A later save can have changed their state.
    pub applied: Vec<WorkspacePath>,
    /// The planned paths that were not changed. Each keeps the state it had.
    pub unresolved: Vec<WorkspacePath>,
    /// Names the state of the planned files before the change.
    pub snapshot_before: String,
    /// Names the state of the planned files after the change.
    pub snapshot_after: String,
    pub verification: Verification,
    pub provider: Provider,
    /// The receipt that restores prior path presence, bytes and modes. `change recover` uses it.
    pub recovery: Recovery,
}

/// What the check said after the plan's file transitions.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum Verification {
    /// The check passed, and the paths still held their planned states when read back.
    Passed {
        /// The check, as a command line.
        by: String,
        /// When the check failed before the change and fails no worse after it: the errors that
        /// it printed, which the change did not add. Left out when the check passed outright.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        existing: Option<String>,
    },
    /// The check ran and failed. The file transitions stay in place.
    Failed {
        /// The check, as a command line.
        by: String,
        /// The end of what the check printed, redacted.
        output: String,
    },
    /// The check passed, but the paths no longer held their planned states at readback.
    Stale { by: String },
    /// The check did not run to an answer, because the writes were incomplete or the check
    /// could not start or was stopped.
    NotRun {
        /// Why no check ended with an answer.
        reason: String,
    },
}

/// The receipt of the bytes that a change replaced, by its identifier in the receipts folder of
/// the caller's state. It names no path on this machine.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Recovery {
    pub receipt: String,
}

/// A reason an applied change is incomplete: a path that was not changed, a check that failed or
/// did not run, or a file the change did not own.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize, thiserror::Error)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum ChangeGap {
    /// The check verified this file through a project that is not part of the change scope.
    #[error("{file} is checked, but no project of the change owns it")]
    UnownedFile { file: WorkspacePath },
    /// A planned path was not changed, because it changed after it was read, or its transition
    /// failed. It keeps the state it had.
    #[error("{file} was not changed: {reason}")]
    Unresolved {
        file: WorkspacePath,
        /// What stopped the write, in the words of the operating system or the change.
        reason: String,
    },
    /// A transition published, but Code Belt could not settle the staging file.
    #[error("{file}: {reason}")]
    StagingUnsettled { file: WorkspacePath, reason: String },
    /// The check ran and failed after the transitions.
    #[error("`{check}` failed after the file transitions, and they stay in place: {output}")]
    VerificationFailed {
        /// The check, as a command line.
        check: String,
        /// The end of what the check printed, redacted.
        output: String,
    },
    /// A changed path no longer held its planned state when the check settled.
    #[error("{file} changed before readback")]
    VerificationStale { file: WorkspacePath },
    /// The check ran with another compiler than the one Code Belt prefers, because that one was
    /// not available. The check is as sound as the compiler that ran.
    #[error("the check ran with {used}, not {wanted}: {reason}")]
    CheckerFallback {
        /// The compiler Code Belt prefers.
        wanted: String,
        /// The compiler that ran instead.
        used: String,
        /// Why the preferred compiler did not run.
        reason: String,
    },
    /// The check did not run to an answer after the transitions.
    #[error("the check did not run: {reason}")]
    VerificationNotRun {
        /// Why the check gave no answer.
        reason: String,
    },
    /// The evidence for a preview left a gap, such as an unresolved import during a rename or
    /// a file the search for a rewrite could not parse.
    #[error("the search left a gap: {gap}")]
    Search { gap: Gap },
    /// An edit of a partial batch that was not made, by its position in the request.
    #[error("edit {edit} left out: {fault}")]
    LeftOut {
        #[specta(type = ait_core::PositiveU32)]
        edit: std::num::NonZeroU32,
        fault: super::batch::EditFault,
    },
}

/// What `change recover` restored to its prior state, and which paths already held that state.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Recovered {
    /// The identifier of the receipt that was put back.
    pub receipt: String,
    /// The paths restored to their prior presence, bytes and mode.
    pub restored: Vec<WorkspacePath>,
    /// The paths that already held their prior state.
    pub skipped: Vec<WorkspacePath>,
}
