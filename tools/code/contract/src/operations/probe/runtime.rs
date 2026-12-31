//! The offline runtime probe projects retained debugger replies to locations and value states.

use std::num::NonZeroU32;

use ait_core::{Operation, Outcome, OutcomeKind, Properties};
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::WorkspacePath;

/// Import a retained MCP debugger run, with an optional baseline run to compare.
#[derive(Clone, Debug, Deserialize, Eq, Hash, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProbeRuntime {
    pub current: RuntimeInput,
    #[serde(default)]
    pub baseline: Option<RuntimeInput>,
    /// Selected local identifiers in the order used by the answer's value lists.
    #[serde(default)]
    pub watch: Vec<String>,
}

/// A selected member of a JSON object of retained debugger runs.
#[derive(Clone, Debug, Deserialize, Eq, Hash, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RuntimeInput {
    pub capture: WorkspacePath,
    pub run: String,
    /// Recorded absolute path prefix to remove for provisional source mapping.
    #[serde(default)]
    pub source_root: Option<String>,
}

/// The projection of the selected runs, limited to the retained replies.
#[derive(Clone, Debug, Deserialize, Eq, Hash, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RuntimeAnswer {
    pub current: RuntimeRun,
    pub baseline: Option<RuntimeRun>,
    pub comparisons: Vec<RuntimeComparison>,
    pub limits: Vec<RuntimeLimit>,
}

/// A run's termination and breakpoint observations.
#[derive(Clone, Debug, Deserialize, Eq, Hash, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RuntimeRun {
    pub end: RuntimeEnd,
    pub sites: Vec<RuntimeSite>,
}

/// What the retained replies establish about the debugger's target process.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum RuntimeEnd {
    NormalExit,
    FailedExit,
    Unknown,
}

/// One recorded source line. A relative file is a provisional path mapping.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RuntimeLocation {
    pub file: Option<WorkspacePath>,
    #[specta(type = ait_core::PositiveU32)]
    pub line: NonZeroU32,
}

/// The requested breakpoint and what the retained replies establish for it.
#[derive(Clone, Debug, Deserialize, Eq, Hash, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RuntimeSite {
    pub requested: RuntimeLocation,
    /// The line the adapter verified, when its binding reply is available.
    pub bound: Option<RuntimeLocation>,
    pub observation: RuntimeObservation,
}

/// Evidence for one breakpoint during the recorded run.
#[derive(Clone, Debug, Deserialize, Eq, Hash, PartialEq, Serialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum RuntimeObservation {
    Hit {
        actual: RuntimeLocation,
        caller: Option<RuntimeLocation>,
        /// States of the requested locals in request order.
        locals: Vec<RuntimeLocal>,
    },
    /// The adapter reported this exact binding verified and unhit at successful exit. The retained
    /// replies do not establish when binding began.
    VerifiedZero {},
    /// The debugger reported an unverified breakpoint at exit.
    Unbound {},
    /// The retained replies leave execution at the requested line unresolved.
    Unresolved {},
}

/// Availability of a selected local's display in the retained frame.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum RuntimeLocal {
    Recorded,
    Missing,
    Ambiguous,
}

/// A pair at the same provisionally mapped requested line.
#[derive(Clone, Debug, Deserialize, Eq, Hash, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RuntimeComparison {
    pub at: RuntimeLocation,
    pub same_observation_kind: bool,
    /// Comparison of retained displays in request order, available for paired stops.
    pub locals: Vec<RuntimeLocalComparison>,
}

/// Equality concerns the display text retained in the probes.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum RuntimeLocalComparison {
    SameDisplay,
    DifferentDisplay,
    Unknown,
}

/// Limits applying to the whole projection.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum RuntimeLimit {
    RetainedRepliesOnly,
    SourceAndArtifactIdentityUnverified,
    BreakpointScopeOnly,
    BindingWindowUnverified,
    LocalDisplaysOnly,
}

/// Which selected run leaves a gap.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum RuntimeSide {
    Current,
    Baseline,
}

/// An unanswered part of the retained evidence question.
#[derive(Clone, Debug, Deserialize, Eq, Hash, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RuntimeGap {
    pub run: RuntimeSide,
    pub at: Option<RuntimeLocation>,
    pub reason: RuntimeGapReason,
}

/// Why the imported evidence could not settle part of the question.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize, Type, thiserror::Error)]
#[serde(rename_all = "snake_case")]
pub enum RuntimeGapReason {
    #[error("process exit was not recorded")]
    ExitUnknown,
    #[error("the process exited unsuccessfully")]
    ExitFailed,
    #[error("no retained breakpoint evidence")]
    NoBreakpointEvidence,
    #[error("the debugger could not verify the binding")]
    Unbound,
    #[error("execution at the requested line is unresolved")]
    BreakpointUnresolved,
    #[error("the adapter placed the breakpoint at another line")]
    BreakpointMoved,
    #[error("no recorded source path maps under the selected prefix")]
    SourceUnmapped,
    #[error("at least one requested local is missing or ambiguous")]
    LocalUnavailable,
    #[error("no site at the same mapped line in the other run")]
    NoPairedSite,
}

/// An input admission or decode failure. It carries no debugger text.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize, Type, thiserror::Error)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum RuntimeRefusal {
    #[error("the workspace could not be admitted")]
    Workspace {},
    #[error("the capture could not be opened as a regular file inside the workspace")]
    CaptureNotRead { run: RuntimeSide },
    #[error("the capture changed while being read")]
    CaptureChanged { run: RuntimeSide },
    #[error("the capture exceeds the 1 MiB input limit")]
    CaptureTooLarge { run: RuntimeSide },
    #[error("give a run name of at most 128 bytes and a non-root absolute source prefix if mapping is requested")]
    InvalidSelection { run: RuntimeSide },
    #[error("select at most 16 distinct local identifiers of at most 64 bytes each")]
    InvalidWatch {},
    #[error("the capture has no run with the requested name")]
    RunNotFound { run: RuntimeSide },
    #[error("the capture could not be decoded as retained MCP debugger replies")]
    InvalidCapture { run: RuntimeSide },
    #[error("the retained replies disagree about the same run")]
    ConflictingReplies { run: RuntimeSide },
    #[error("the run exceeds the limit of 128 breakpoint sites")]
    TooManySites { run: RuntimeSide },
}

/// The verdict of an offline runtime probe.
pub type RuntimeOutcome = Outcome<RuntimeAnswer, RuntimeGap, RuntimeRefusal>;

impl Operation for ProbeRuntime {
    const KEY: &'static str = "probe-runtime";
    const COMMAND: &'static str = "code-belt probe-runtime";
    const QUESTION: &'static str = "Import or compare retained debugger runs without returning raw values.";
    const PROPERTIES: Properties = Properties::READ;
    const ENDINGS: &'static [OutcomeKind] = &[
        OutcomeKind::Answered,
        OutcomeKind::Incomplete,
        OutcomeKind::Refused,
        OutcomeKind::Cancelled,
    ];
    type Answer = RuntimeAnswer;
    type Gap = RuntimeGap;
    type Refusal = RuntimeRefusal;
}
