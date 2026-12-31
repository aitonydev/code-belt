//! `match`: where a structural pattern occurs, in every file of its language in scope.
//!
//! A pattern has no name, its population is every file of one language, and a match is not a
//! declaration, so `match` is its own operation. The same pattern is the plan step of a rewrite.

pub(crate) mod pattern;

#[cfg(test)]
#[path = "matching/wire_tests.rs"]
mod wire_tests;

use ait_core::{Operation, Outcome, OutcomeKind, Properties};
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::model::{LineText, Origin, Span, WorkspacePath};
pub use pattern::{CaptureName, CaptureRequirement, ModulePath, Pattern, PatternError, RewriteRule};

/// Asks where a structural pattern occurs. Without a scope, every file of the language in the
/// workspace is searched.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Match {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expect: Option<crate::ListExpectation>,
    pub pattern: Pattern,
    #[serde(default)]
    pub scope: Option<WorkspacePath>,
}

impl Operation for Match {
    const KEY: &'static str = "match";
    const COMMAND: &'static str = "code-belt match";
    const QUESTION: &'static str = "Where a structural pattern occurs in the workspace.";
    const PROPERTIES: Properties = Properties::READ;
    const ENDINGS: &'static [OutcomeKind] = &OutcomeKind::ALL;
    type Answer = MatchAnswer;
    type Gap = crate::model::Gap;
    type Refusal = MatchRefusal;
}

/// Every match, in the order of file and position, with the files that were searched.
///
/// `searched` is the population: each file of the language in scope, whether or not it held a
/// match. A file that could not be searched is a gap, never a silent omission.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MatchAnswer {
    pub matches: Vec<Matched>,
    pub searched: Vec<WorkspacePath>,
    pub origin: Origin,
    pub limits: Vec<MatchLimit>,
    #[serde(deserialize_with = "crate::model::evidence_text")]
    #[specta(type = crate::model::NonEmptyEvidenceText)]
    pub snapshot: String,
}

/// One match: the span of the whole pattern and the captures it holds.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Matched {
    pub span: Span,
    pub line: LineText,
    pub captures: Vec<Capture>,
}

/// One capture of a match. `module` is set only for a capture that the pattern requires to
/// resolve. It is the spelling of an import, or the workspace file for a declaration-file
/// requirement.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Capture {
    pub name: CaptureName,
    pub span: Span,
    pub text: String,
    pub module: Option<ModulePath>,
}

/// What the answer did not establish by construction. Each limit names a boundary of the
/// matcher, so a caller reads a match with its meaning.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum MatchLimit {
    /// The pattern compares syntax trees. It does not know the type of any expression.
    SyntaxOnly {},
    /// A captured name resolves only through an import in its own file. A name declared in
    /// the file, reached by a glob import, or from another file is not resolved.
    ResolutionFromImportsOnly {},
}

/// Why a `match` is not answered. An unknown language or a broken pattern stops the question
/// before any file is read.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum MatchRefusal {
    /// The pattern text does not parse as one node of the language.
    InvalidPattern {
        #[serde(deserialize_with = "crate::model::evidence_text")]
        #[specta(type = crate::model::NonEmptyEvidenceText)]
        reason: String,
    },
    /// The workspace folder could not be read, so no file of it was searched.
    WorkspaceNotRead {
        #[serde(deserialize_with = "crate::model::evidence_text")]
        #[specta(type = crate::model::NonEmptyEvidenceText)]
        reason: String,
    },
    /// The scope names no file or folder that can be read.
    ScopeNotRead {
        scope: WorkspacePath,
        #[serde(deserialize_with = "crate::model::evidence_text")]
        #[specta(type = crate::model::NonEmptyEvidenceText)]
        reason: String,
    },
}

/// How one `match` ends.
pub type MatchOutcome = Outcome<MatchAnswer, crate::model::Gap, MatchRefusal>;
