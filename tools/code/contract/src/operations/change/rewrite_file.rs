//! A native ast-grep YAML rule stream, planned and applied by Code Belt's existing change owner.

use ait_core::{Effect, Effected, Operation, Properties};
use serde::{Deserialize, Serialize};
use specta::Type;

use super::{ChangeDone, ChangeGap, ChangePlan, WRITE_ENDINGS};
use crate::{Refusal, WorkspacePath};

/// Rewrites source with the ordered rules of a workspace-relative ast-grep YAML file.
/// Rules share one language family and must each offer one unambiguous fix.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ChangeRewriteFile {
    pub file: WorkspacePath,
    #[serde(default)]
    pub scope: Option<WorkspacePath>,
    #[serde(default)]
    pub apply: bool,
    /// Repeat a single rule to a fixpoint; multiple ordered rules always settle together.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub settle: bool,
}

impl Operation for ChangeRewriteFile {
    const KEY: &'static str = "change-rewrite-file";
    const COMMAND: &'static str = "code-belt change rewrite-file";
    const QUESTION: &'static str = "Plan or apply the ordered fixes of an ast-grep YAML rule file.";
    const PROPERTIES: Properties = Properties::of(Effect::LocalWrite).destructive().previewed();
    const ENDINGS: &'static [ait_core::OutcomeKind] = WRITE_ENDINGS;
    type Answer = Effected<ChangePlan, ChangeDone>;
    type Gap = ChangeGap;
    type Refusal = Refusal;
}

/// The same planned/applied settlement as an inline rewrite.
pub type ChangeRewriteFileOutcome = ait_core::Outcome<Effected<ChangePlan, ChangeDone>, ChangeGap, Refusal>;
