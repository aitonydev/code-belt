use super::basis::{NonEmptyEvidenceText, optional_evidence_text};
use super::evidence::{EvidenceSource, Origin};
use super::symbol::SymbolName;
use super::workspace::{Position, WorkspacePath};
use crate::operations::file::FileTarget;
use crate::operations::show::Lines;
use serde::{Deserialize, Serialize};
use specta::Type;
use std::num::NonZeroU32;

/// One part of the population that Code Belt could not examine.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum Gap {
    /// A source file of the workspace could not be read, so the answer cannot say whether it
    /// holds an occurrence.
    UnreadableFile {
        file: WorkspacePath,
        /// What stopped the read, in the words of the operating system.
        reason: String,
    },
    /// A folder of the workspace could not be read, so the answer cannot say which source files
    /// it holds.
    UnreadableFolder {
        folder: WorkspacePath,
        /// What stopped the read, in the words of the operating system.
        reason: String,
    },
    /// The scan of the workspace's source files stopped before every file was read, because a
    /// reader panicked while it held the scan state. Nothing the scan read is used.
    ScanInterrupted {
        /// What interrupted the scan, in words.
        reason: String,
    },
    /// The reader gave no verdict for occurrences in this file.
    NoVerdict {
        file: WorkspacePath,
        /// Where each of those occurrences starts.
        at: Vec<Position>,
        /// Why the reader could not resolve the occurrence.
        reason: String,
        /// An absent format target established by the read. Omitted for uncertainty. SQL table
        /// absence covers the admitted format sources; column absence is at this statement in
        /// the named migration. Neither establishes the state of a running database.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        missing_target: Option<Box<FileTarget>>,
    },
    /// The provider's list of references and its verdict at each occurrence are two answers to
    /// one question. They disagree about occurrences in this file.
    MethodsDisagree {
        file: WorkspacePath,
        /// Where each of those occurrences starts.
        at: Vec<Position>,
    },
    /// A standalone check ran, but no project supplies this file's intended compiler options.
    UnownedFile { file: WorkspacePath },
    /// The provider had not finished loading the workspace, so it was asked nothing about the
    /// occurrences in this file: an answer that loading could still change is no verdict.
    ProviderNotReady {
        file: WorkspacePath,
        /// Where each of those occurrences starts.
        at: Vec<Position>,
        /// How long Code Belt waited, in words.
        reason: String,
    },
    /// Two evidence sources gave conflicting answers at these positions.
    SourcesDisagree {
        file: WorkspacePath,
        at: Vec<Position>,
        first: Box<Origin>,
        second: Box<Origin>,
    },
    /// The parser could not recover enough of the file to examine it.
    UnparsedFile { file: WorkspacePath, origin: Origin },
    /// A required program could not provide evidence.
    EvidenceSourceUnavailable {
        source: EvidenceSource,
        program: String,
        install: String,
    },
    /// A module specifier could not be resolved.
    UnresolvedImport {
        file: WorkspacePath,
        at: Vec<Position>,
        specifier: String,
    },
    UnknownSqlDialect {
        file: WorkspacePath,
        // A missing declaration has no dialect token.
        #[serde(default, deserialize_with = "optional_evidence_text")]
        #[specta(type = Option<NonEmptyEvidenceText>)]
        dialect: Option<String>,
    },
    /// A part of a snippet that `show` does not read. A snippet has no file, so the part is named
    /// by its lines.
    SnippetNotRead { lines: Lines, reason: String },
    /// A language provider does not offer a capability that the question asks of it, so the
    /// question was not sent to it.
    CapabilityUnavailable {
        provider: String,
        capability: String,
        /// Why the provider does not offer it.
        reason: String,
    },
    /// The provider gave a definition at a place of this file that Code Belt cannot name as a
    /// declaration: the place holds no identifier of code, or it is an import binding that the
    /// provider stopped at.
    DefinitionNotPlaced { file: WorkspacePath, reason: String },
    /// A type of a hierarchy is not placed at its name: its file lies outside the workspace (no
    /// file is named), or its text does not hold the name at the place the provider gave.
    HierarchyNotPlaced {
        file: Option<WorkspacePath>,
        reason: String,
    },
    /// A file in a language that no provider reads holds the name the question asks about, so it
    /// may hold a reference that Code Belt does not examine. Nothing is claimed about its places.
    UnreadLanguage {
        file: WorkspacePath,
        /// The extension of the file, which names its language, for example `astro`.
        language: String,
    },
    /// Fallow keeps an export of a package that may be published, through the package's export map or
    /// as its default entry. An importer outside the workspace may use it, so the workspace alone
    /// cannot say the export is unused. The answer is incomplete at these places, and never a yes.
    PublicPackageExport {
        file: WorkspacePath,
        /// Where the declaration of the export starts.
        at: Vec<Position>,
        /// The name in the package's `package.json`.
        package: String,
        /// The export-map key that reaches the file, for example `./*`, or `.` for the package root.
        export: String,
    },
    /// A step of a call chain whose question was not answered in full. The chain names the
    /// declaration that the step asked, and the gaps of the step are gaps of the chain too.
    ChainStep {
        #[specta(type = ait_core::PositiveU32)]
        depth: NonZeroU32,
        file: WorkspacePath,
        name: SymbolName,
        #[specta(type = ait_core::PositiveU32)]
        line: NonZeroU32,
        /// What stopped the step from being answered in full, in words.
        reason: String,
    },
}
