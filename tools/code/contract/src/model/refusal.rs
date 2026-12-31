use super::language::LanguageName;
use super::symbol::{Selector, SymbolName};
use super::workspace::{Position, Span, WorkspacePath};
use crate::operations::file::FileTarget;
use serde::{Deserialize, Serialize};
use specta::Type;
use std::num::NonZeroU32;

/// Why Code Belt will not answer.
#[derive(Clone, Debug, Deserialize, Eq, thiserror::Error, Hash, Type, PartialEq, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum Refusal {
    /// The operation requires a selector that names a symbol.
    #[error("this operation requires a symbol target")]
    SymbolTargetRequired {},
    /// The workspace folder could not be read, so no file of it was examined.
    #[error("the workspace could not be read: {reason}")]
    WorkspaceNotRead {
        /// What stopped the read, in the words of the operating system.
        reason: String,
    },
    /// The file that the selector names could not be read.
    #[error("{file} could not be read: {reason}")]
    TargetFileNotRead {
        file: WorkspacePath,
        /// What stopped the read, in the words of the operating system.
        reason: String,
    },
    /// The format reader proved that the selected target has no declaration.
    #[error("the selected format target is missing")]
    FormatTargetMissing { target: FileTarget },
    /// The file declares no symbol with this name.
    #[error("{file} declares no symbol {name}")]
    SymbolNotFound {
        file: WorkspacePath,
        name: SymbolName,
    },
    /// The file declares more than one symbol with this name. Code Belt never picks one: the caller
    /// asks again with the line of the declaration that is meant.
    #[error(
        "the name is declared more than once, at lines {}; ask again with one of these lines",
        .declarations.iter().map(|span| span.start().line.to_string()).collect::<Vec<_>>().join(", ")
    )]
    TargetAmbiguous { declarations: Vec<Span> },
    /// Code Belt has no language provider for this file.
    #[error("Code Belt has no language provider for {file}")]
    NoProviderForFile { file: WorkspacePath },
    /// The place names no identifier of code: it is outside every identifier, or in a comment or a
    /// string. Code Belt asks the provider only about an identifier.
    #[error("{file}:{at} holds no identifier of code to look up")]
    NoIdentifierAt { file: WorkspacePath, at: Position },
    /// A file changed while the answer was built, so the answer would rest on two states of the
    /// workspace.
    #[error("{file} changed after Code Belt last read or wrote it")]
    SnapshotChanged { file: WorkspacePath },
    /// The language provider failed.
    #[error("the language provider {}: {detail}", .stage.words())]
    ProviderFailed {
        stage: ProviderStage,
        /// What went wrong at that stage, as the provider or its transport said it.
        detail: String,
    },
    /// A change was refused, and nothing of it is left in the files.
    #[error("{why}")]
    ChangeRefused { why: crate::ChangeRefusal },
    /// The target is a snippet, and no text of it came with the request.
    #[error("a snippet needs its text: give the source of the snippet with the request")]
    SnippetTextRequired {},
    /// Text came with a target that is not a snippet.
    #[error("text is given only with a snippet target, not with this target")]
    TextNeedsSnippet {},
    /// The snippet is longer than `show` reads.
    #[error(
        "the snippet is longer than the {} bytes that show reads",
        crate::operations::show::SNIPPET_MAX_BYTES
    )]
    SnippetTooLarge {},
    /// `show` does not answer this kind of target, and it names the target.
    #[error(
        "show does not answer {}: its target is a symbol, a file, a folder or a snippet",
        .selector.words()
    )]
    ShowTargetNotSupported { selector: Selector },
    /// A saved continuation no longer describes the admitted snapshot.
    #[error("the outline snapshot changed or is unavailable; run the original show again")]
    StaleContinuation {},
    /// The language that the snippet names is not one that Code Belt reads. `known` lists the languages
    /// that Code Belt reads.
    #[error(
        "the language {language} is not one that Code Belt reads; the known languages are {}",
        .known.iter().map(|known| known.name()).collect::<Vec<_>>().join(", ")
    )]
    UnknownLanguage {
        language: String,
        known: Vec<LanguageName>,
    },
    /// The snippet is not read, because its text does not parse or its language lacks what it needs.
    #[error("the snippet in {} is not read: {reason}", .language.name())]
    SnippetNotRead {
        language: LanguageName,
        /// What went wrong, in words.
        reason: String,
    },
    /// A call chain walks more than one level, and only a call can be walked: the usage is not
    /// `call`.
    #[error("a call chain of {depth} levels walks calls, so it needs the usage call")]
    ChainNeedsCallUsage {
        #[specta(type = ait_core::PositiveU32)]
        depth: NonZeroU32,
    },
    /// The chain is deeper than Code Belt answers. `bound` is the deepest chain that it answers.
    #[error("a call chain of {depth} levels is deeper than the {bound} levels that Code Belt answers")]
    ChainDepthAboveBound {
        #[specta(type = ait_core::PositiveU32)]
        depth: NonZeroU32,
        bound: u32,
    },
}

/// Where the language provider failed, so that a caller can act without reading its words.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderStage {
    /// The server is on the path and did not start.
    Start,
    /// A request was refused, was not answered within its bound, or the server went away.
    Request,
    /// The server answered in a form that Code Belt cannot read, or that contradicts itself.
    Answer,
}

impl ProviderStage {
    /// The stage in words, for the text of a refusal.
    #[must_use]
    pub const fn words(self) -> &'static str {
        match self {
            Self::Start => "did not start",
            Self::Request => "did not answer a request",
            Self::Answer => "gave an answer that Code Belt cannot use",
        }
    }
}
