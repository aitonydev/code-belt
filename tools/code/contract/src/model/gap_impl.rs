use super::gap::Gap;
use super::workspace::{Position, WorkspacePath};
use std::fmt;

impl Gap {
    /// Diagnostics for a source file that a parser could not examine.
    pub(super) fn fmt_parser(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnparsedFile { file, origin } => write!(out, "{origin} could not parse {file}"),
            Self::UnknownSqlDialect { file, dialect } => match dialect {
                Some(dialect) => write!(
                    out,
                    "{file} declares the unsupported SQL dialect {dialect:?}"
                ),
                None => write!(out, "{file} has no SQL dialect declaration"),
            },
            _ => Err(fmt::Error),
        }
    }

    /// The workspace path affected by the gap, when the gap has one.
    pub const fn location(&self) -> Option<&WorkspacePath> {
        match self {
            Self::UnreadableFile { file, .. }
            | Self::UnreadableFolder { folder: file, .. }
            | Self::NoVerdict { file, .. }
            | Self::MethodsDisagree { file, .. }
            | Self::UnownedFile { file }
            | Self::ProviderNotReady { file, .. }
            | Self::SourcesDisagree { file, .. }
            | Self::UnparsedFile { file, .. }
            | Self::UnknownSqlDialect { file, .. }
            | Self::UnresolvedImport { file, .. }
            | Self::UnreadLanguage { file, .. }
            | Self::PublicPackageExport { file, .. }
            | Self::ChainStep { file, .. }
            | Self::DefinitionNotPlaced { file, .. }
            | Self::HierarchyNotPlaced { file: Some(file), .. } => Some(file),
            Self::EvidenceSourceUnavailable { .. }
            | Self::CapabilityUnavailable { .. }
            | Self::HierarchyNotPlaced { file: None, .. }
            | Self::SnippetNotRead { .. }
            | Self::ScanInterrupted { .. } => None,
        }
    }

    /// The positions named by a gap that affects particular places in a file.
    pub fn positions(&self) -> &[Position] {
        match self {
            Self::NoVerdict { at, .. }
            | Self::MethodsDisagree { at, .. }
            | Self::ProviderNotReady { at, .. }
            | Self::SourcesDisagree { at, .. }
            | Self::PublicPackageExport { at, .. }
            | Self::UnresolvedImport { at, .. } => at,
            Self::UnreadableFile { .. }
            | Self::UnreadableFolder { .. }
            | Self::UnownedFile { .. }
            | Self::UnparsedFile { .. }
            | Self::UnknownSqlDialect { .. }
            | Self::EvidenceSourceUnavailable { .. }
            | Self::CapabilityUnavailable { .. }
            | Self::HierarchyNotPlaced { .. }
            | Self::DefinitionNotPlaced { .. }
            | Self::UnreadLanguage { .. }
            | Self::SnippetNotRead { .. }
            | Self::ChainStep { .. }
            | Self::ScanInterrupted { .. } => &[],
        }
    }

    /// Diagnostics for an attempted read or the verdicts it could not establish.
    pub(super) fn fmt_attempt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        let at = self.at_words();
        match self {
            Self::UnreadableFile { file, reason } | Self::UnreadableFolder { folder: file, reason } => {
                let prefix = matches!(self, Self::UnreadableFolder { .. })
                    .then_some("the folder ")
                    .unwrap_or_default();
                write!(out, "{prefix}{file} could not be read: {reason}")
            }
            Self::MethodsDisagree { file, .. } | Self::SourcesDisagree { file, .. } => {
                write!(
                    out,
                    "in {file} {} disagree{at}",
                    self.disagreeing_evidence()
                )
            }
            Self::NoVerdict { file, reason, .. } | Self::ProviderNotReady { file, reason, .. } => {
                write!(out, "{file} {}{at}: {reason}", self.unsettled())
            }
            Self::UnresolvedImport { file, specifier, .. } => write!(out, "{file} has an unresolved import {specifier:?}{at}"),
            Self::UnreadLanguage { file, language } => write!(
                out,
                "{file} is in {language}, a language that no provider reads, and it holds the name, so it may hold a reference that Code Belt does not examine"
            ),
            Self::PublicPackageExport { file, package, export, .. } => write!(
                out,
                "{file} is reached through the export {export} of the package {package}, which may be published, so a consumer outside this workspace may use it"
            ),
            Self::DefinitionNotPlaced { file, reason } => write!(
                out,
                "the provider's definition in {file} names no declaration: {reason}"
            ),
            Self::UnownedFile { .. }
            | Self::UnparsedFile { .. }
            | Self::UnknownSqlDialect { .. }
            | Self::EvidenceSourceUnavailable { .. }
            | Self::CapabilityUnavailable { .. }
            | Self::HierarchyNotPlaced { .. }
            | Self::SnippetNotRead { .. }
            | Self::ChainStep { .. }
            | Self::ScanInterrupted { .. } => Err(fmt::Error),
        }
    }

    /// The places of the gap after ` at `, or nothing when it names none.
    fn at_words(&self) -> String {
        let places: Vec<String> = self.positions().iter().map(Position::to_string).collect();
        if places.is_empty() {
            return String::new();
        }
        format!(" at {}", places.join(", "))
    }

    fn disagreeing_evidence(&self) -> std::borrow::Cow<'static, str> {
        match self {
            Self::SourcesDisagree { first, second, .. } => format!("{first} and {second}").into(),
            _ => "the list of references and the verdict".into(),
        }
    }

    /// Why the occurrences of a gap with a reason have no verdict, in words: the provider was
    /// asked and gave none, or it was not asked at all.
    const fn unsettled(&self) -> &'static str {
        if matches!(self, Self::ProviderNotReady { .. }) {
            "was not asked about"
        } else {
            "has no verdict"
        }
    }
}
