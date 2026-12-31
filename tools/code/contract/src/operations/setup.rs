//! `setup`: what a project needs for Code Belt to answer about it, and the guidance that its agents read.
use ait_core::{Effect, Operation, Outcome, OutcomeKind, Properties};
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::model::{EvidenceAvailability, Gap, LanguageName, Refusal, WorkspacePath};

/// Reads which languages the workspace holds, and shows or writes the guidance for its agents.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Setup {
    /// Write the guidance. Without it nothing is written.
    #[serde(default)]
    pub apply: bool,
}

/// One language that the workspace holds, and whether its language server can start.
#[derive(Clone, Debug, Deserialize, Eq, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SetupLanguage {
    pub language: LanguageName,
    pub server: EvidenceAvailability,
}

/// How the guidance in the file stands to the text that this build gives.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Type, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum GuidanceState {
    /// The file holds no guidance of Code Belt, or there is no file.
    Absent,
    /// The file holds another text between Code Belt's two marks.
    Different,
    /// The file already held this text.
    Current,
    /// This call wrote the text.
    Written,
}

/// The guidance for agents: a short text between two marks, which no other part of the file joins.
#[derive(Clone, Debug, Deserialize, Eq, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SetupGuidance {
    pub file: WorkspacePath,
    pub state: GuidanceState,
    /// The whole text, with its marks.
    pub text: String,
    /// The files that an agent reads in place of `file` and that do not import it, missing ones included.
    pub not_imported_by: Vec<WorkspacePath>,
}

#[derive(Clone, Debug, Deserialize, Eq, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SetupAnswer {
    /// Every language with a source file in the workspace that has a language server, in the order
    /// of the contract.
    pub languages: Vec<SetupLanguage>,
    pub guidance: SetupGuidance,
}

pub type SetupOutcome = Outcome<SetupAnswer, Gap, Refusal>;

impl Operation for Setup {
    const KEY: &'static str = "setup";
    const COMMAND: &'static str = "code-belt setup";
    const QUESTION: &'static str = "What this project needs for Code Belt to answer about it, and the guidance for its agents, which --apply writes to AGENTS.md.";
    const PROPERTIES: Properties = Properties::of(Effect::LocalWrite).idempotent().previewed();
    const ENDINGS: &'static [OutcomeKind] = &[OutcomeKind::Answered, OutcomeKind::Refused];
    type Answer = SetupAnswer;
    type Gap = Gap;
    type Refusal = Refusal;
}
