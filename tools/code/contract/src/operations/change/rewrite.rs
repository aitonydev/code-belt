//! `change rewrite`: every match of a structural pattern replaced by a template.
//!
//! The matches are the ones that `match` gives for the same pattern and scope. The plan writes each
//! match as the template, with the text that the match bound to each capture. With `apply`, the
//! change owner writes the plan and verifies it. A match that the template cannot be written for is
//! left unwritten and named as a gap, so the outcome is incomplete.

use ait_core::{Effect, Effected, Operation, Outcome, OutcomeKind, Properties};
use serde::{Deserialize, Serialize};
use specta::Type;

use super::WRITE_ENDINGS;
use super::plan::ChangePlan;
use super::settle::{ChangeDone, ChangeGap};
use crate::model::{Refusal, WorkspacePath};
use crate::operations::matching::{Pattern, RewriteRule};

/// Asks for every match of a pattern to be replaced by a template. Without `apply` the answer is the
/// plan, and nothing is written.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ChangeRewrite {
    /// The pattern whose matches are rewritten, with its language.
    pub pattern: Pattern,
    /// The template that replaces each match. Each `$NAME` of it is the text that the match bound to
    /// that capture. It can name only the captures of the pattern.
    pub replacement: String,
    /// A source file or a folder of the workspace. Left out: every file of the language.
    #[serde(default)]
    pub scope: Option<WorkspacePath>,
    /// Write the edits and verify them. Without it the answer is the plan, and nothing is written.
    #[serde(default)]
    pub apply: bool,
    /// Further rules, in the language of the pattern, after the first. Any further rule, or `settle`,
    /// makes the change settled: the rules run on the text in memory in priority order, and after a
    /// rule changes the text the run starts again from the first rule, until no rule changes it. A
    /// rule thus runs only when every rule before it is settled, so a rule that removes an import
    /// goes last. The plan holds the end of the run, and the check runs once on it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rules: Vec<RewriteRule>,
    /// Run the rules until nothing matches, so a match inside a match is rewritten on a later pass.
    /// Without it, two matches that overlap are refused.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub settle: bool,
}

impl ChangeRewrite {
    /// Whether the rules run in passes to a fixpoint rather than once.
    pub const fn settled(&self) -> bool {
        self.settle || !self.rules.is_empty()
    }
}

/// How one `change rewrite` ends. A plan or an applied change with no gap is `Answered`. A search
/// that left a gap, a match that was not written, or a check that failed is `Incomplete`.
pub type ChangeRewriteOutcome = Outcome<Effected<ChangePlan, ChangeDone>, ChangeGap, Refusal>;

impl Operation for ChangeRewrite {
    const KEY: &'static str = "change-rewrite";
    const COMMAND: &'static str = "code-belt change rewrite";
    const QUESTION: &'static str =
        "Rewrite every match of a structural pattern by a template: plan the edits, or apply and verify them.";
    // Destructive: the files change. Not idempotent: the matches are found again after an apply, so a
    // second apply can rewrite what the first one wrote. Previewed: the plan is the default.
    const PROPERTIES: Properties = Properties::of(Effect::LocalWrite).destructive().previewed();
    const ENDINGS: &'static [OutcomeKind] = WRITE_ENDINGS;
    type Answer = Effected<ChangePlan, ChangeDone>;
    type Gap = ChangeGap;
    type Refusal = Refusal;
}
