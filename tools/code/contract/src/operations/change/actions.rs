use ait_core::{Effected, Operation, OutcomeKind, Properties};
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::model::{Provider, Refusal, Span, WorkspacePath};

/// A provider action shown for one source range.
#[derive(Clone, Debug, Deserialize, Eq, Hash, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ListedAction {
    /// Stable for the same action returned by the same provider and source state.
    pub name: String,
    pub title: String,
    pub kind: Option<String>,
    /// False when the provider returned a command without an edit.
    pub has_edit: bool,
    pub has_command: bool,
}

/// Lists actions offered by the language provider for a range.
#[derive(Clone, Debug, Deserialize, Eq, Hash, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ChangeActionList {
    pub span: Span,
}

/// The provider's actions for the requested span.
#[derive(Clone, Debug, Deserialize, Eq, Hash, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ChangeActionListAnswer {
    pub actions: Vec<ListedAction>,
    pub provider: Provider,
}

pub type ChangeActionListOutcome = ait_core::Outcome<ChangeActionListAnswer, super::ChangeGap, Refusal>;

impl Operation for ChangeActionList {
    const KEY: &'static str = "change-list";
    const COMMAND: &'static str = "code-belt change list";
    const QUESTION: &'static str = "List the language provider's actions for a source span.";
    const PROPERTIES: Properties = Properties::READ;
    const ENDINGS: &'static [OutcomeKind] = &[
        OutcomeKind::Answered,
        OutcomeKind::Incomplete,
        OutcomeKind::Refused,
        OutcomeKind::Cancelled,
        OutcomeKind::Unavailable,
    ];
    type Answer = ChangeActionListAnswer;
    type Gap = super::ChangeGap;
    type Refusal = Refusal;
}

/// Implements the operation of a previewed provider write: it plans the write, and applies it
/// only when asked. The two write operations share every constant but their names.
macro_rules! previewed_write {
    ($request:ident, $key:literal, $command:literal, $question:literal) => {
        impl Operation for $request {
            const KEY: &'static str = $key;
            const COMMAND: &'static str = $command;
            const QUESTION: &'static str = $question;
            const PROPERTIES: Properties = super::PREVIEWED_WRITE;
            const ENDINGS: &'static [OutcomeKind] = super::WRITE_ENDINGS;
            type Answer = Effected<super::ChangePlan, super::ChangeDone>;
            type Gap = super::ChangeGap;
            type Refusal = Refusal;
        }
    };
}

/// Plans or applies one provider action selected by its listed name.
#[derive(Clone, Debug, Deserialize, Eq, Hash, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ChangeAction {
    pub span: Span,
    pub action: String,
    #[serde(default)]
    pub apply: bool,
}

pub type ChangeActionOutcome = ait_core::Outcome<Effected<super::ChangePlan, super::ChangeDone>, super::ChangeGap, Refusal>;

previewed_write!(
    ChangeAction,
    "change-action",
    "code-belt change action",
    "Plan or apply one language-provider action for a source span."
);

/// Plans or applies the provider's source.organizeImports action for one file.
#[derive(Clone, Debug, Deserialize, Eq, Hash, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ChangeImports {
    pub file: WorkspacePath,
    #[serde(default)]
    pub apply: bool,
}

pub type ChangeImportsOutcome = ait_core::Outcome<Effected<super::ChangePlan, super::ChangeDone>, super::ChangeGap, Refusal>;

previewed_write!(
    ChangeImports,
    "change-imports",
    "code-belt change imports",
    "Organize and repair imports through the language provider."
);
