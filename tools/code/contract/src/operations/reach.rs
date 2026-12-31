//! The files and tests that depend on a change set.

use std::num::NonZeroU32;

use ait_core::{Operation, Outcome, OutcomeKind, Properties};
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::model::AnswerBasis;
use crate::{ChangeSet, Declaration, FrameworkUse, Gap, ModuleEdge, Origin, Refusal, Span, SymbolName, WorkspacePath};

#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Reach {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expect: Option<crate::ListExpectation>,
    pub change: ChangeSet,
    pub depth: ReachDepth,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ReachDepth {
    Direct,
    Transitive,
}

#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ReachAnswer {
    pub changed: Vec<ChangedDeclaration>,
    pub reached: Vec<Reached>,
    /// Current conventions that use a changed or reached file.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub framework_uses: Vec<FrameworkUse>,
    /// Workspace-relative paths of test files in the change or its reach.
    pub tests: Vec<WorkspacePath>,
    /// The workspace files that the reach does not examine, each with its reason. A file named
    /// here is neither reached nor a gap: the reason says why no change of it can reach the change.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub left_out: Vec<LeftOut>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub closure: Option<ClosureCertificate>,
    #[serde(flatten)]
    pub basis: AnswerBasis,
}

/// The scope and independent target inventory discharged for a Rust reach answer.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ClosureCertificate {
    pub question: String,
    pub snapshot: String,
    pub configuration: ClosureConfiguration,
    pub inventory: String,
    pub partitions: Vec<ClosurePartition>,
}

#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ClosureConfiguration {
    pub cargo_features: String,
}

#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ClosurePartition {
    pub manifest: WorkspacePath,
    pub target: String,
    pub root: WorkspacePath,
    pub kinds: Vec<String>,
    pub edition: String,
    pub before: bool,
    pub relation: String,
    pub origin: Origin,
    pub verdict: ClosureVerdict,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ClosureVerdict {
    Resolved,
    Excluded,
}

/// A workspace file that a reach answer leaves out, and the reason.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LeftOut {
    pub file: WorkspacePath,
    pub reason: LeftOutReason,
}

/// Why a file is left out of a reach answer.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum LeftOutReason {
    /// No Cargo target of the workspace includes the file, and the file is unchanged.
    NotCompiled,
    /// The change is Rust only, and the file is in a language whose files no Rust file depends on.
    OtherLanguage,
}

/// A file reached through its first edge on a shortest path to a changed file.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Reached {
    pub via: ReachedVia,
    #[specta(type = ait_core::PositiveU32)]
    pub depth: NonZeroU32,
    /// The edge was read in the Git tree before the change.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub before: bool,
}

/// What reached a file. A file that refers to a changed symbol is reached by that place; a file
/// that depends on a reached file is reached by the module edge to it.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(untagged)]
pub enum ReachedVia {
    /// The module edge from the reached file to the file that it depends on.
    Edge(ModuleEdge),
    /// The first place in the reached file that refers to the changed symbol: a reference that the
    /// compiler resolves to it, or the declaration of an implementation of it.
    Reference { at: Span },
}

impl ReachedVia {
    /// The file that is reached by this edge or place.
    pub const fn file(&self) -> &WorkspacePath {
        match self {
            Self::Edge(edge) => edge.from.file(),
            Self::Reference { at } => at.file(),
        }
    }
}

/// A declaration selected by path or affected by a Git change.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ChangedDeclaration {
    pub name: SymbolName,
    pub declaration: Declaration,
    pub change: DeclarationChange,
    pub origin: Origin,
}

#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum DeclarationChange {
    Selected {},
    Added {},
    Removed {},
    SignatureChanged {},
    BodyChanged {},
    VisibilityChanged {},
    Renamed { from: SymbolName },
    Moved { from: WorkspacePath },
}

pub type ReachOutcome = Outcome<ReachAnswer, Gap, Refusal>;

impl Operation for Reach {
    const KEY: &'static str = "reach";
    const COMMAND: &'static str = "code-belt reach";
    const QUESTION: &'static str = "What a change set can affect and which tests reach it.";
    const PROPERTIES: Properties = Properties::READ;
    const HOST_OPTIONS: &'static [ait_core::HostOption] = super::session::SESSIONS;
    const ENDINGS: &'static [OutcomeKind] = &OutcomeKind::ALL;
    type Answer = ReachAnswer;
    type Gap = Gap;
    type Refusal = Refusal;
}
