use super::basis::{NonEmptyEvidenceText, Provider, changed_files, evidence_text};
use super::line_text::LineText;
use super::workspace::{Span, WorkspacePath};
use serde::{Deserialize, Serialize};
use specta::Type;
use std::fmt;

/// The evidence source that can establish a fact, independent of the program that runs it.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EvidenceSource {
    Syntax,
    ExactSyntax,
    LanguageProvider,
    ConventionSource,
    ModuleGraph,
    StructuralMatcher,
    Index,
}

impl EvidenceSource {
    const LABELS: [(Self, &'static str); 7] = [
        (Self::Syntax, "syntax"),
        (Self::ExactSyntax, "exact syntax"),
        (Self::LanguageProvider, "language provider"),
        (Self::ConventionSource, "convention source"),
        (Self::ModuleGraph, "module graph"),
        (Self::StructuralMatcher, "structural matcher"),
        (Self::Index, "index"),
    ];

    /// All evidence sources, in the order shown by `describe`.
    pub fn all() -> impl ExactSizeIterator<Item = Self> {
        Self::LABELS.into_iter().map(|(source, _)| source)
    }
}

impl fmt::Display for EvidenceSource {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (_, label) = Self::LABELS
            .iter()
            .find(|(source, _)| source == self)
            .ok_or(fmt::Error)?;
        out.write_str(label)
    }
}

/// The source and the versioned program that produced one fact.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Origin {
    pub source: EvidenceSource,
    pub program: Provider,
}

/// A file that a framework uses by its conventions, with no reference to it in the code: an
/// Expo route, a Next.js page, a Convex function. The origin names the convention source and
/// the version of the program that reported it.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FrameworkUse {
    /// The framework's plugin name as the convention source gives it, for example `expo-router`.
    pub framework: String,
    /// The workspace file that the framework uses.
    pub file: WorkspacePath,
    pub origin: Origin,
}

/// A compiler registration declared in source. This is neither a text reference nor proof
/// that the declaration is active in the selected build configuration.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CompilerRegistration {
    pub kind: CompilerRegistrationKind,
    pub declaration: Span,
    pub attribute: Span,
    /// A cfg or `cfg_attr` context was observed on this declaration or an enclosing syntax
    /// node. False does not establish activation: other files and build inputs may control it.
    pub conditional: bool,
    pub origin: Origin,
}

/// The compiler mechanism named by a source registration.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CompilerRegistrationKind {
    GlobalAllocator,
}

/// A runnable associated with this declaration: reported by a native provider in its admitted
/// project view, or read from syntax where the language's toolchain runs it. The origin says which.
/// It is not a claim that the command ran or every cfg is active.
/// Suggested arguments and environment are not part of this projection.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Runnable {
    pub declaration: Span,
    pub label: LineText,
    pub kind: RunnableKind,
    pub origin: Origin,
}

/// The technology that runs a declaration-associated runnable: one that a native provider
/// reports, or a language's own toolchain, which calls a Go `main`, `init` or test function and
/// a Java `main` with no reference in the code.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Type, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RunnableKind {
    Cargo,
    Shell,
    Go,
    Java,
}

impl fmt::Display for RunnableKind {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Cargo => out.write_str("cargo"),
            Self::Shell => out.write_str("shell"),
            Self::Go => out.write_str("go"),
            Self::Java => out.write_str("java"),
        }
    }
}

impl fmt::Display for CompilerRegistrationKind {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::GlobalAllocator => out.write_str("global_allocator"),
        }
    }
}

impl fmt::Display for Origin {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            out,
            "{} ({} {})",
            self.source, self.program.name, self.program.version
        )
    }
}

/// Whether a fact rests on the current workspace content.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Freshness {
    /// The source examined the current content for this answer.
    Live {},
    /// The indexed fact rests on content that still matches the snapshot.
    Fresh { snapshot: String },
    /// These files differ from the ones the indexed fact rests on.
    Stale {
        #[serde(deserialize_with = "evidence_text")]
        #[specta(type = NonEmptyEvidenceText)]
        snapshot: String,
        #[serde(deserialize_with = "changed_files")]
        #[specta(type = Vec<WorkspacePath>)]
        changed: Vec<WorkspacePath>,
    },
    /// The index does not hold the fact yet.
    Pending {},
}
