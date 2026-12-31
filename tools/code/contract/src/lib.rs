//! The contract of Code Belt: the types that its callers rely on.
//!
//! These Rust types are the source. The files in `generated/` (the JSON Schema, the operation
//! list and the TypeScript types) are made from them, and a test fails when a committed file
//! differs from what this crate makes. Nobody edits a generated file by hand.
//!
//! `model` holds the values that operations share. `operations` holds one file for each
//! operation. A rule about a value lives in the constructor of its type, and nowhere else.
//!
//! A caller counts result lists. Rewrite execution summaries retain their own replacement counts:
//! intermediate passes are coalesced into final edits, so those counts cannot be derived from them.
//!
//! This crate depends on the shared toolkit and on no other crate of the workspace. It reads no
//! file and starts no process. No type of a language server appears here.

mod expectation;
pub mod generated;
pub use expectation::ListExpectation;
mod model;
mod next;
pub use next::Next;
mod operations {
    pub(crate) mod ask;
    pub(crate) mod can_delete;
    pub(crate) mod chain;
    pub(crate) mod change;
    pub(crate) mod file;
    pub(crate) mod find;
    pub(crate) mod matching;
    pub(crate) mod probe;
    pub(crate) mod reach;
    pub(crate) mod refs;
    pub(crate) mod session;
    pub(crate) mod setup;
    pub(crate) mod show;
    pub(crate) mod unused;
    pub(crate) mod uses;
}

pub use model::{
    AnswerBasis, ChangeSet, CodeSymbol, CompilerRegistration, CompilerRegistrationKind, Declaration, DescribeAnswer,
    EvidenceAvailability, EvidenceSource, FileRole, FrameworkUse, Freshness, Gap, GitRevision, Holder, LanguageEvidence,
    LanguageName, Limit, LineText, Origin, OtherOccurrence, Position, Provider, ProviderProfile, ProviderSelection,
    ProviderStage, Reference, Refusal, Runnable, RunnableKind, Selector, SourceAvailability, Span, SymbolName, Usage, Verdict,
    WorkspacePath, WorkspacePathError,
};
pub use operations::ask::{ASK_MAX_BYTES, Ask, AskAnswer, AskGap, AskOutcome, AskPart, AskRefusal, MAX_QUESTIONS};
pub use operations::can_delete::{
    CanDeleteAnswer, CanDeleteEntry, CanDeleteMany, CanDeleteOutcome, CanDeleteRefusal, MAX_TARGETS,
};
pub use operations::chain::{
    CHAIN_DEPTH_BOUND, CallChain, ChainEnd, ChainLevel, ChainLink, ChainNode, LinkStatus, admit_depth,
};
pub use operations::change::{
    BATCH_MAX_BYTES, BadEdit, BatchChange, BatchDone, BatchEdit, BatchFile, BatchPlan, ChangeAction, ChangeActionList,
    ChangeActionListAnswer, ChangeActionListOutcome, ChangeActionOutcome, ChangeApply, ChangeApplyOutcome, ChangeBatch,
    ChangeBatchOutcome, ChangeDelete, ChangeDeleteOutcome, ChangeDone, ChangeGap, ChangeImports, ChangeImportsOutcome,
    ChangeIntent, ChangeMove, ChangeMoveOutcome, ChangePlan, ChangeRecover, ChangeRecoverOutcome, ChangeRefusal, ChangeRename,
    ChangeRenameOutcome, ChangeReplace, ChangeReplaceOutcome, ChangeRewrite, ChangeRewriteFile, ChangeRewriteFileOutcome,
    ChangeRewriteOutcome, DifferingLine, Edit, EditFault, EditRange, FileChange, FileMode, ListedAction, MentioningFile,
    Mentions, PlannedFile, Recovered, Recovery, ReplaceDone, ReplacePlan, Replacement, RewriteCount, Verification,
};
pub use operations::file::{DeclarationUse, FileAnswer, FileOutcome, FileTarget, FormatReference, ModuleEdge, ModuleEdgeKind};
pub use operations::find::{Definition, Find, FindAnswer, FindOutcome, Found};
pub use operations::matching::{
    Capture, CaptureName, CaptureRequirement, Match, MatchAnswer, MatchLimit, MatchOutcome, MatchRefusal, Matched, ModulePath,
    Pattern, PatternError, RewriteRule,
};
pub use operations::probe::runtime::{
    ProbeRuntime, RuntimeAnswer, RuntimeComparison, RuntimeEnd, RuntimeGap, RuntimeGapReason, RuntimeInput, RuntimeLimit,
    RuntimeLocal, RuntimeLocalComparison, RuntimeLocation, RuntimeObservation, RuntimeOutcome, RuntimeRefusal, RuntimeRun,
    RuntimeSide, RuntimeSite,
};
pub use operations::probe::{
    CrossingSource, GeneratedEvidenceReason, GeneratedSubject, GeneratedVerdict, GeneratorId, Probe, ProbeAnswer, ProbeClass,
    ProbeGap, ProbeName, ProbeOutcome, ProbeSite, SitePlace,
};
pub use operations::reach::{
    ChangedDeclaration, ClosureCertificate, ClosureConfiguration, ClosurePartition, ClosureVerdict, DeclarationChange, LeftOut,
    LeftOutReason, Reach, ReachAnswer, ReachDepth, ReachOutcome, Reached, ReachedVia,
};
pub use operations::refs::{Consideration, Refs, RefsAnswer, RefsOutcome, RefsSymbolOutcome, RefsValue};
pub use operations::session::{
    ServerState, ServerStatus, SessionGap, SessionSettlement, SessionStatus, SessionStatusAnswer, SessionStatusOutcome,
    SessionStop, SessionStopAnswer, SessionStopOutcome, StoppedSession,
};
pub use operations::setup::{GuidanceState, Setup, SetupAnswer, SetupGuidance, SetupLanguage, SetupOutcome};
pub use operations::show::{
    DeclarationSources, EmbeddedColumn, EmbeddedName, EmbeddedReading, EmbeddedRegion, FactSource, FileOutline, FolderEntry,
    HierarchyKind, HierarchyType, Imported, InlinedDeclaration, InlinedMeaning, InlinedReference, Lines, Outlined,
    ReExportSources, ReExported, SNIPPET_MAX_BYTES, SchemaFinding, SchemaSeverity, Show, ShowAnswer, ShowOutcome,
    ShownDeclaration, ShownSymbol, SnippetDeclaration, SnippetOutline, SourcedDeclaration, SymbolKind, SyntaxReason,
    TypeHierarchy,
};
pub use operations::unused::{Unused, UnusedAnswer, UnusedDeclaration, UnusedFile, UnusedOutcome};

pub use operations::uses::{OutgoingReference, UsedSymbol, Uses, UsesAnswer, UsesOutcome, UsesSymbolOutcome, UsesValue};
