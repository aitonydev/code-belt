//! `unused`: which declarations in a scope nothing in the workspace refers to.
//!
//! Each declaration is judged by the question of `refs`, with its two methods: it is unused only
//! when that answer is complete and nothing depends on it. A declaration whose answer is
//! incomplete is in no list, and the gaps of its answer are the gaps of this one.
use ait_core::{Operation, Outcome, OutcomeKind, Properties};
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::model::{
    CompilerRegistration, Declaration, FrameworkUse, Gap, Limit, Origin, Provider, Refusal, Runnable, SymbolName, WorkspacePath,
};

/// Asks which declarations and files in a scope nothing in the workspace reaches.
///
/// The population counts examined source files in the scope. Within those files, Code Belt judges
/// top-level TypeScript declarations and Rust items, including inline modules and items in an
/// `impl` of a type itself.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Unused {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expect: Option<crate::ListExpectation>,
    /// A source file or folder. Omitted or null: the entire admitted workspace.
    #[serde(default)]
    pub scope: Option<WorkspacePath>,
}

/// Confirmed unused declarations and files, with undecided inputs retained as named gaps.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UnusedAnswer {
    pub unused: Vec<UnusedDeclaration>,
    /// The declarations that have no known use and that a gap keeps from being called unused. Every
    /// other declaration of the scope is used or in `unused`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub undecided: Vec<UnusedDeclaration>,
    /// Confirmed unused files, once per workspace path and in path order.
    pub unused_files: Vec<UnusedFile>,
    /// The files of the scope that a framework uses by its conventions. A declaration in one of
    /// them is used, so it is in no list of `unused`.
    pub framework_uses: Vec<FrameworkUse>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub compiler_registrations: Vec<CompilerRegistration>,
    /// Native provider runnables of declarations judged within this scope.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub runnables: Vec<Runnable>,
    /// The kinds of use that this answer does not claim to cover.
    pub limits: Vec<Limit>,
    /// Names the state of the files that this answer rests on.
    pub snapshot: String,
    /// The providers that judged the declarations: one for each language of the scope.
    pub providers: Vec<Provider>,
}

/// One declaration that nothing refers to.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UnusedDeclaration {
    pub name: SymbolName,
    pub declaration: Declaration,
}

/// One file that no admitted dependency or execution entry reaches.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UnusedFile {
    pub file: WorkspacePath,
    pub origin: Origin,
}

/// How one `unused` ends.
pub type UnusedOutcome = Outcome<UnusedAnswer, Gap, Refusal>;

impl Operation for Unused {
    const KEY: &'static str = "unused";
    const COMMAND: &'static str = "code-belt unused";
    const QUESTION: &'static str = "Which declarations in a scope does nothing in the workspace refer to?";
    const PROPERTIES: Properties = Properties::READ;
    const HOST_OPTIONS: &'static [ait_core::HostOption] = super::session::SESSIONS;
    const ENDINGS: &'static [OutcomeKind] = &OutcomeKind::ALL;
    type Answer = UnusedAnswer;
    type Gap = Gap;
    type Refusal = Refusal;
}
