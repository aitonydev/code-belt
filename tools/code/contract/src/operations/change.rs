//! `change rename` and `change apply`: a change that Code Belt plans, and writes only when asked.
//!
//! A change is a plan first. `change rename` gives the edits that the language server computes,
//! each file they rest on with its digest, and a snapshot name. `change apply` takes such a plan
//! back, admits it again and refuses it when any file has changed since it was read. An applied
//! change writes each file in one step, keeps the bytes it replaced in a receipt, and runs the
//! type check of the language. When the check fails, or a write stops, the edits stay in the
//! files and the outcome is incomplete. Nothing is restored automatically.
//!
//! The server gives edits and no error for a rename onto a name that is already taken. So Code Belt
//! refuses the rename itself when a file that the edits touch already spells the new name in
//! code. The rule is cautious: it can refuse a rename that would have been sound.
use ait_core::{Effect, Effected, Operation, OutcomeKind, Properties};
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::model::{Refusal, Selector, WorkspacePath};

mod actions;
mod batch;
mod delete;
mod plan;
#[cfg(test)]
#[path = "change/plan_wire_tests.rs"]
mod plan_wire_tests;
mod refusal;
#[cfg(test)]
#[path = "change/refusal_tests.rs"]
mod refusal_tests;
mod replace;
#[cfg(test)]
#[path = "change/replace_wire_tests.rs"]
mod replace_wire_tests;
mod rewrite;
mod rewrite_file;
#[cfg(test)]
#[path = "change/rewrite_wire_tests.rs"]
mod rewrite_wire_tests;
mod settle;

pub use actions::{
    ChangeAction, ChangeActionList, ChangeActionListAnswer, ChangeActionListOutcome, ChangeActionOutcome, ChangeImports,
    ChangeImportsOutcome, ListedAction,
};
pub use batch::{
    BATCH_MAX_BYTES, BadEdit, BatchChange, BatchDone, BatchEdit, BatchFile, BatchPlan, ChangeBatch, ChangeBatchOutcome,
    DifferingLine, EditFault,
};
pub use delete::{ChangeDelete, ChangeDeleteOutcome};
pub use plan::{
    ChangeIntent, ChangePlan, Edit, EditRange, FileChange, FileMode, MentioningFile, Mentions, PlannedFile, RewriteCount,
};
pub use refusal::ChangeRefusal;
pub use replace::{ChangeReplace, ChangeReplaceOutcome, ReplaceDone, ReplacePlan, Replacement};
pub use rewrite::{ChangeRewrite, ChangeRewriteOutcome};
pub use rewrite_file::{ChangeRewriteFile, ChangeRewriteFileOutcome};
pub use settle::{ChangeDone, ChangeGap, Recovered, Recovery, Verification};

/// Asks for the rename of a symbol, everywhere the compiler resolves it.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ChangeRename {
    pub target: Selector,
    /// The new name: one identifier.
    pub new_name: String,
    /// Write the edits and verify them. Without it the answer is the plan, and nothing is
    /// written.
    #[serde(default)]
    pub apply: bool,
    /// Write the edits although the search left gaps, once you have read the places they name. The
    /// answer still names them, and stays incomplete.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub accept_gaps: bool,
}

/// Plans a checked file move and its import repairs.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ChangeMove {
    pub from: WorkspacePath,
    pub to: WorkspacePath,
    /// Rename the file and repair its imports, then verify the resulting workspace.
    #[serde(default)]
    pub apply: bool,
    /// Write the edits although the search left gaps, once you have read the places they name. The
    /// answer still names them, and stays incomplete.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub accept_gaps: bool,
}

pub type ChangeMoveOutcome = ait_core::Outcome<Effected<ChangePlan, ChangeDone>, ChangeGap, Refusal>;

impl Operation for ChangeMove {
    const KEY: &'static str = "change-move";
    const COMMAND: &'static str = "code-belt change move";
    const QUESTION: &'static str = "Plan a file move and its import repairs, or apply and verify them.";
    const PROPERTIES: Properties = <ChangeRename as Operation>::PROPERTIES;
    const ENDINGS: &'static [OutcomeKind] = WRITE_ENDINGS;
    type Answer = Effected<ChangePlan, ChangeDone>;
    type Gap = ChangeGap;
    type Refusal = Refusal;
}

/// Applies a plan only if the current preview of its intent is complete and identical. The plan
/// carries no authority to change a file by itself.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ChangeApply {
    pub plan: ChangePlan,
}

/// Asks for a receipt to be put back: each path returns to its prior presence, bytes and mode only
/// while it still matches the state after the change. A changed path refuses recovery.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ChangeRecover {
    /// The identifier of the receipt that `change apply` printed: 32 lowercase hexadecimal digits.
    pub receipt: String,
}

/// How one `change rename` ends. A verified change is `Answered`. An applied change that was not
/// fully written or verified is `Incomplete`, and its value still holds what was written.
pub type ChangeRenameOutcome = ait_core::Outcome<Effected<ChangePlan, ChangeDone>, ChangeGap, Refusal>;

/// How one `change apply` ends.
pub type ChangeApplyOutcome = ait_core::Outcome<ChangeDone, ChangeGap, Refusal>;

/// How one `change recover` ends. A recovery that stops part way is `Incomplete`, and its value names
/// the files that it put back.
pub type ChangeRecoverOutcome = ait_core::Outcome<Recovered, ChangeGap, Refusal>;

impl Operation for ChangeRename {
    const KEY: &'static str = "change-rename";
    const COMMAND: &'static str = "code-belt change rename";
    const QUESTION: &'static str =
        "Rename a symbol everywhere the compiler resolves it: plan the edits, or apply and verify them.";
    // Idempotent: a second apply finds no symbol with the old name and is refused, so it changes
    // nothing more. Not open world: the type check runs offline, inside the workspace. Previewed:
    // the plan is the default and `--apply` the write.
    const PROPERTIES: Properties = PREVIEWED_WRITE;
    const HOST_OPTIONS: &'static [ait_core::HostOption] = super::session::SESSIONS;
    const ENDINGS: &'static [OutcomeKind] = &OutcomeKind::ALL;
    type Answer = Effected<ChangePlan, ChangeDone>;
    type Gap = ChangeGap;
    type Refusal = Refusal;
}

/// The properties of a change that writes files after a preview: `--apply` is the write.
const PREVIEWED_WRITE: Properties = Properties::of(Effect::LocalWrite)
    .destructive()
    .idempotent()
    .previewed();

/// The endings of each operation that writes files: a change ends in one of these outcomes.
const WRITE_ENDINGS: &[OutcomeKind] = &[
    OutcomeKind::Answered,
    OutcomeKind::Incomplete,
    OutcomeKind::Refused,
    OutcomeKind::Cancelled,
    OutcomeKind::Unavailable,
];

impl Operation for ChangeApply {
    const KEY: &'static str = "change-apply";
    const COMMAND: &'static str = "code-belt change apply";
    const QUESTION: &'static str =
        "Apply a plan from a change preview: refuse it if its files changed, then apply, verify and keep a recovery receipt.";
    // Idempotent: once applied, the files no longer match the plan's digests, so a second apply is
    // refused and changes nothing. Destructive: the files change.
    const PROPERTIES: Properties = Properties::of(Effect::LocalWrite)
        .destructive()
        .idempotent();
    const ENDINGS: &'static [OutcomeKind] = WRITE_ENDINGS;
    type Answer = ChangeDone;
    type Gap = ChangeGap;
    type Refusal = Refusal;
}

impl Operation for ChangeRecover {
    const KEY: &'static str = "change-recover";
    const COMMAND: &'static str = "code-belt change recover";
    const QUESTION: &'static str = "Restore the prior presence, bytes and mode of each path in an applied change receipt. A path changed since refuses the whole recovery.";
    // Idempotent: a file that already holds its earlier bytes is skipped. Destructive: the files change.
    const PROPERTIES: Properties = Properties::of(Effect::LocalWrite)
        .destructive()
        .idempotent();
    const ENDINGS: &'static [OutcomeKind] = WRITE_ENDINGS;
    type Answer = Recovered;
    type Gap = ChangeGap;
    type Refusal = Refusal;
}
