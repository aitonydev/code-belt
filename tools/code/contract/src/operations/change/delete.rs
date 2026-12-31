use ait_core::{Operation, OutcomeKind, Properties};
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::operations::change::{ChangeDone, ChangeGap, ChangePlan};
use crate::{Refusal, Selector};

/// Deletes a symbol or file only when live can-delete evidence has no dependents, and is complete
/// or its gaps are accepted.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ChangeDelete {
    pub target: Selector,
    /// Write the edits and verify them. Without it the answer is a plan, and nothing is written.
    #[serde(default)]
    pub apply: bool,
    /// Delete although the search left gaps, once you have read the places they name. The
    /// answer still names them, and stays incomplete.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub accept_gaps: bool,
}

pub type ChangeDeleteOutcome = ait_core::Outcome<ait_core::Effected<ChangePlan, ChangeDone>, ChangeGap, Refusal>;

impl Operation for ChangeDelete {
    const KEY: &'static str = "change-delete";
    const COMMAND: &'static str = "code-belt change delete";
    const QUESTION: &'static str = "Delete a symbol or file only when live can-delete evidence is complete and empty.";
    const PROPERTIES: Properties = <super::ChangeRename as Operation>::PROPERTIES;
    const ENDINGS: &'static [OutcomeKind] = <super::ChangeRename as Operation>::ENDINGS;
    type Answer = ait_core::Effected<ChangePlan, ChangeDone>;
    type Gap = ChangeGap;
    type Refusal = Refusal;
}
