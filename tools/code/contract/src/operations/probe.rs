//! `probe`: one named instrument that asks a review question of a scope.
//!
//! A probe names its population: every file of the scope that it examined. Each site that it
//! classifies carries the class it gave and the evidence that decided it. What it could not
//! classify, and each file it could not read, is a gap of the answer, so an answer with a gap is
//! incomplete and never clean.
use ait_core::{Operation, Outcome, OutcomeKind, Properties};
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::Gap;
use crate::model::{AnswerBasis, LineText, Origin, Position, Refusal, Span, SymbolName, WorkspacePath};

mod generated;
mod name;
pub(crate) mod runtime;

pub use generated::{GeneratedEvidenceReason, GeneratedSubject, GeneratedVerdict, GeneratorId};

pub use name::ProbeName;

/// Asks one probe about a scope.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Probe {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expect: Option<crate::ListExpectation>,
    pub name: ProbeName,
    /// A source file or folder. Omitted or null: the entire admitted workspace.
    #[serde(default)]
    pub scope: Option<WorkspacePath>,
}

/// The answer of one probe over its population.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProbeAnswer {
    pub name: ProbeName,
    /// Every file that the probe examined, in order of path: the population of the answer.
    pub examined: Vec<WorkspacePath>,
    /// Every site that the probe classified, in order of file and position.
    pub sites: Vec<ProbeSite>,
    #[serde(flatten)]
    pub basis: AnswerBasis,
}

/// One site that a probe classified, with the class it gave it and the evidence behind it.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProbeSite {
    pub file: WorkspacePath,
    pub place: SitePlace,
    pub class: ProbeClass,
    pub origin: Origin,
}

/// Where a site is: a declaration's name in its file, or the file as a whole.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum SitePlace {
    /// The name of a declaration, where its file declares it.
    Declaration { span: Span, line_text: LineText },
    /// An expression that the source reads from outside the program, where it stands.
    Expression { span: Span, line_text: LineText },
    /// The file as a whole, for a judgement about a module.
    Module {},
}

/// What a probe concluded about a site. Each probe has its own classes, and the agent judges
/// only the sites that the facts cannot decide.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum ProbeClass {
    /// A value read from outside the program reaches a typed use through a validator in the
    /// same expression, so a wrong shape is refused when it is read.
    Validated { source: CrossingSource },
    /// A value read from outside the program is cast to a type. The compiler does not check the
    /// cast at run time, so a wrong shape passes unnoticed.
    Asserted { source: CrossingSource },
    /// A value read from outside the program is used with no validator and no cast at the site.
    Unchecked { source: CrossingSource },
    /// A name its file exports, with the other files the provider resolves as consumers.
    PublicExport {
        /// Absent when live coverage could not establish all consumers.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        consumers: Option<Vec<WorkspacePath>>,
    },
    /// One module's distinct neighbors. Instability is outgoing divided by incoming plus outgoing
    /// and is undefined for an isolated module. A self-import counts as a cycle, not a neighbor.
    Coupling {
        incoming: Vec<WorkspacePath>,
        outgoing: Vec<WorkspacePath>,
        cycle_members: Vec<WorkspacePath>,
    },
    /// A declaration that the live unused query found had no users.
    UnusedDeclaration { name: SymbolName },
    /// One confirmed unused file, projected from the live unused answer.
    UnusedFile {},
    /// A file reached by a framework convention.
    FrameworkUse { framework: String },
    /// A product declaration with no direct test reference or reachable consumer file.
    UnreachedByTests { name: SymbolName },
    /// An imported dependency decorator with a literal string token.
    InjectionToken { token: String },
    /// A complete comparison of an admitted generator output to the same source snapshot.
    GeneratedFreshness {
        subject: GeneratedSubject,
        freshness: GeneratedVerdict,
    },
}

/// Where a value from outside the program is read.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CrossingSource {
    /// A call of `JSON.parse`.
    JsonParse,
    /// A call of a `json()` method, which reads a response or a request body.
    ResponseJson,
    /// A read of `process.env`.
    EnvironmentVariable,
}

/// A gap of a probe's answer: a file or a site it could not classify.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum ProbeGap {
    /// A gap that the questions of the workspace share: an unreadable file or a parse failure.
    Source { gap: Gap },
    /// A declaration the probe could not classify, with the reason in its own words.
    Unclassified {
        file: WorkspacePath,
        at: Vec<Position>,
        reason: String,
    },
    /// The provider could not read the exports' consumers. Their counts remain unknown.
    ConsumersNotRead { reason: String },
    /// The evidence needed to judge one generator output was unavailable or did not match.
    GeneratedEvidence {
        owner: WorkspacePath,
        artifact: Option<WorkspacePath>,
        reason: GeneratedEvidenceReason,
    },
}

/// How one `probe` ends.
pub type ProbeOutcome = Outcome<ProbeAnswer, ProbeGap, Refusal>;

impl Operation for Probe {
    const KEY: &'static str = "probe";
    const COMMAND: &'static str = "code-belt probe";
    const QUESTION: &'static str = "Run a named probe over a scope: what its population says about the review question.";
    const PROPERTIES: Properties = Properties::READ;
    const HOST_OPTIONS: &'static [ait_core::HostOption] = super::session::SESSIONS;
    const ENDINGS: &'static [OutcomeKind] = &OutcomeKind::ALL;
    type Answer = ProbeAnswer;
    type Gap = ProbeGap;
    type Refusal = Refusal;
}
