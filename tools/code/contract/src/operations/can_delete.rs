//! `can-delete` for several symbols, files or anchors at once in request order.
//!
//! Every entry is judged live, so no entry reads from an index and none carries a yes field: the
//! references and the verdicts of each target are the answer, and a caller reads them.
use ait_core::{Operation, Outcome, OutcomeKind, Properties};
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::model::{Gap, Refusal, Selector};
use crate::operations::refs::RefsOutcome;

/// The most targets that one request may name. A longer request is refused whole, never cut.
pub const MAX_TARGETS: usize = 32;

/// Asks what refers to each selected symbol, file or anchor.
///
/// Each target is the selector of one `can-delete`. Duplicate targets are answered at their own
/// positions.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CanDeleteMany {
    pub targets: Vec<Selector>,
}

/// One live answer for each target, in the order of the request.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CanDeleteAnswer {
    pub entries: Vec<CanDeleteEntry>,
}

/// One verdict with the target that it answers.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CanDeleteEntry {
    pub target: Selector,
    pub outcome: RefsOutcome,
}

/// The request that is refused as a whole, before any target is asked.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum CanDeleteRefusal {
    /// The request names no target.
    NoTargets {},
    /// The request names more targets than `MAX_TARGETS`.
    TooManyTargets {},
    /// A target must be a symbol, file or anchor. The wire name is retained for prior callers.
    SymbolTargetRequired {},
    /// The workspace of the request could not be opened, so no target was asked.
    Workspace { refusal: Refusal },
}

/// How one `can-delete` of several targets ends.
pub type CanDeleteOutcome = Outcome<CanDeleteAnswer, Gap, CanDeleteRefusal>;

impl Operation for CanDeleteMany {
    const KEY: &'static str = "can-delete-many";
    const COMMAND: &'static str = "code-belt can-delete-many";
    const QUESTION: &'static str = "Can each of several symbols, files or anchors be deleted?";
    const PROPERTIES: Properties = Properties::READ;
    const HOST_OPTIONS: &'static [ait_core::HostOption] = super::session::SESSIONS;
    const ENDINGS: &'static [OutcomeKind] = &OutcomeKind::ALL;
    type Answer = CanDeleteAnswer;
    type Gap = Gap;
    type Refusal = CanDeleteRefusal;
}
