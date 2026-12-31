//! The outline of a snippet: the declarations of source that a caller gives in the language it names.
//! A snippet has no file, so its declarations give lines and not spans.

use serde::{Deserialize, Serialize};
use specta::Type;

use super::outline::{Lines, SymbolKind};
use super::source::DeclarationSources;
use crate::model::{LanguageName, LineText, SymbolName};

/// The outline of a snippet, in the language that the request named.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SnippetOutline {
    pub language: LanguageName,
    /// The declarations of the snippet, in the order of position.
    pub declarations: Vec<SnippetDeclaration>,
}

/// One declaration of a snippet, with the declarations that it holds.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SnippetDeclaration {
    pub name: SymbolName,
    pub kind: SymbolKind,
    /// Whether the snippet exports it. Left out when the language has no export that `show` reads.
    pub exported: Option<bool>,
    /// The head of the declaration, on one line, as `ShownDeclaration::signature` gives it.
    pub signature: LineText,
    /// The first and the last line of the whole declaration, both included, counted in the snippet.
    pub lines: Lines,
    #[expect(
        clippy::use_self,
        reason = "Specta rc.28 cannot expand recursive Self in its Type derive; the explicit owner preserves the same Rust and Serde type"
    )]
    pub members: Vec<SnippetDeclaration>,
    /// Present for Rust, whose syntax fallback has no loaded project context.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sources: Option<DeclarationSources>,
}
