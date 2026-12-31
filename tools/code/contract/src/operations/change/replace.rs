//! `change replace`: a declaration replaced by new text, anchored to its syntax node.
//!
//! The span of the edit starts at the first of the doc comments and attributes that sit directly
//! above the declaration, and ends at the end of its syntax node. In TypeScript the attributes are
//! decorators, and the doc comments are `JSDoc` comments. A doc comment or attribute is attached when
//! no blank line and no other comment separates it from the declaration. Its inner
//! doc comments (`//!` in Rust) belong to the enclosing scope and stay where they are. So a
//! replacement that brings its own doc comment leaves exactly one, and a replacement with no doc
//! comment removes the old one.

use ait_core::{Effect, Effected, Operation, Outcome, OutcomeKind, Properties};
use serde::{Deserialize, Serialize};
use specta::Type;

use super::plan::ChangePlan;
use super::settle::{ChangeDone, ChangeGap};
use crate::model::{Refusal, Selector, Span};

/// Asks for one declaration to be replaced by the new text. The declaration is chosen as `show`
/// chooses it: the symbol that the target names, with its line when the name is shared.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ChangeReplace {
    /// The declaration to replace: a symbol of one file.
    pub target: Selector,
    /// The whole new declaration, with its doc comment and attributes if it has them. It must
    /// parse and declare exactly one item, and the file must parse with it in place.
    pub text: String,
    /// Write the edit and verify it. Without it the answer is the plan, and nothing is written.
    #[serde(default)]
    pub apply: bool,
}

/// The span of a replacement in the file before the change, and the span that the new text takes
/// in the file after it.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Replacement {
    /// What the edit removes: the declaration with its attached doc comments and attributes.
    pub old: Span,
    /// What the new text puts in its place.
    pub new: Span,
}

/// The plan of a replacement: the spans it takes, and the change that writes them.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ReplacePlan {
    pub replacement: Replacement,
    pub change: ChangePlan,
}

/// A replacement that was applied: its spans, and how the change settled.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ReplaceDone {
    pub replacement: Replacement,
    pub change: ChangeDone,
}

/// How one `change replace` ends. A verified replacement is `Answered`. An applied replacement that
/// was not fully written or verified is `Incomplete`, and its value keeps the edit and its receipt.
pub type ChangeReplaceOutcome = Outcome<Effected<ReplacePlan, ReplaceDone>, ChangeGap, Refusal>;

impl Operation for ChangeReplace {
    const KEY: &'static str = "change-replace";
    const COMMAND: &'static str = "code-belt change replace";
    const QUESTION: &'static str = "Replace one declaration by the new text, anchored to its syntax node and not to matching old text: plan the edit, or apply and verify it.";
    // Destructive: the file changes. Not idempotent: the plan rests on the digest of the file, so a
    // second apply finds a changed file and is refused. Previewed: the plan is the default.
    const PROPERTIES: Properties = Properties::of(Effect::LocalWrite).destructive().previewed();
    const ENDINGS: &'static [OutcomeKind] = &[
        OutcomeKind::Answered,
        OutcomeKind::Incomplete,
        OutcomeKind::Refused,
        OutcomeKind::Cancelled,
        OutcomeKind::Unavailable,
    ];
    type Answer = Effected<ReplacePlan, ReplaceDone>;
    type Gap = ChangeGap;
    type Refusal = Refusal;
}
