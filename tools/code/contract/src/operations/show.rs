//! `show`: what a symbol is, what a file or a folder holds, or what a snippet of source holds. No
//! language server is needed: the outline is read from the syntax tree, and the inlined meaning is
//! read from the index.

mod embedded;
mod folder;
mod hierarchy;
mod meaning;
mod outline;
mod snippet;
mod source;

pub use embedded::{EmbeddedColumn, EmbeddedName, EmbeddedReading, EmbeddedRegion};
pub use folder::FolderEntry;
pub use hierarchy::{HierarchyKind, HierarchyType, TypeHierarchy};
pub use meaning::{InlinedDeclaration, InlinedMeaning, InlinedReference};
pub use outline::{
    FileOutline, Imported, Lines, Outlined, ReExported, ShownDeclaration, ShownSymbol, SourcedDeclaration, SymbolKind,
};
pub use snippet::{SnippetDeclaration, SnippetOutline};
pub use source::{DeclarationSources, FactSource, ReExportSources, SyntaxReason};

use std::num::NonZeroU32;

use ait_core::{Operation, Outcome, OutcomeKind, Properties};
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::Next;
use crate::model::{Gap, Refusal, Selector, SymbolName, WorkspacePath};

/// The most bytes of a snippet that `show` reads. A longer snippet is refused by name.
pub const SNIPPET_MAX_BYTES: usize = 1 << 20;

/// Asks what a symbol is, what a file or a folder holds, or what a snippet of source holds.
///
/// The target is a symbol, which is named in the file that declares it; a file, whose outline is
/// given, or the outline of a folder when the path names a folder; a folder; or a snippet, which is
/// the source in `text` in the language that the target names. `text` is given with a snippet and
/// with no other target. Any other target is refused by name. The population is the one file, the
/// one folder or the one snippet: it is read, or the request is refused.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Show {
    pub target: Selector,
    /// The source of a snippet. A snippet needs it, and no other target takes it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// Asks for the supertypes and the subtypes of the named type, instead of its declarations.
    /// A request without it, and every request that a `next` command gives, asks for declarations.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hierarchy: bool,
    /// An optional budget in characters for a page of inlined meaning. Omit it to get all of the
    /// inlined meaning available for the target in one answer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(type = Option<ait_core::PositiveU32>)]
    pub budget: Option<NonZeroU32>,
    /// Where a continued file answer resumes: after the declaration that starts on this line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(type = Option<ait_core::PositiveU32>)]
    pub after_line: Option<NonZeroU32>,
    /// Where a continued folder answer resumes: after this file in its ranking.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after_file: Option<WorkspacePath>,
    /// The opaque snapshot token supplied by a paged outline. Omit it for a live seek.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub continuation: Option<String>,
}

impl Operation for Show {
    const KEY: &'static str = "show";
    const COMMAND: &'static str = "code-belt show";
    const QUESTION: &'static str = "What a symbol is, with its declarations and source text, what a file or folder holds, or what a snippet of source holds.";
    const PROPERTIES: Properties = Properties::READ;
    const HOST_OPTIONS: &'static [ait_core::HostOption] = super::session::SESSIONS;
    const ENDINGS: &'static [OutcomeKind] = <crate::Find as Operation>::ENDINGS;
    type Answer = ShowAnswer;
    type Gap = Gap;
    type Refusal = Refusal;
}

/// What `show` answers: a symbol, a file, a folder or a snippet, as the request asked. A file answer
/// gives its whole outline and the inlined meaning of each declaration that fits the budget. A folder
/// answer gives each ranked file and the full lists that fit the budget. `next` asks for the rest.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum ShowAnswer {
    Symbol {
        symbol: ShownSymbol,
    },
    File {
        outline: FileOutline,
        meaning: Vec<InlinedDeclaration>,
        /// Schema errors reported for JSON or YAML files. An empty list means validation ran and
        /// found no errors; a missing language server ends the operation as unavailable.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        validation: Vec<SchemaFinding>,
        next: Option<Next>,
    },
    Folder {
        folder: WorkspacePath,
        entries: Vec<FolderEntry>,
        next: Option<Next>,
    },
    /// The type hierarchy of a type. `hierarchy` is absent when the provider does not offer the
    /// hierarchy: a gap of the answer names the reason, and no list is empty for that reason.
    Hierarchy {
        symbol: SymbolName,
        hierarchy: Option<TypeHierarchy>,
    },
    /// The declarations of a snippet, read from its text without a file or a language server.
    Snippet {
        outline: SnippetOutline,
    },
}

/// A schema rule that the language server found invalid in a JSON or YAML file.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SchemaFinding {
    pub span: crate::model::Span,
    pub severity: SchemaSeverity,
    pub message: String,
}

/// How serious one schema finding is, as the language server reported it.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SchemaSeverity {
    Error,
    Warning,
    Information,
    Hint,
    Unknown,
}

/// How one `show` ends.
pub type ShowOutcome = Outcome<ShowAnswer, Gap, Refusal>;
