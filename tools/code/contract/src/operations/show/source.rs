//! Compact source labels for Rust outline facts.

use serde::{Deserialize, Serialize};
use specta::Type;

/// The source that established one field of a Rust outline.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum FactSource {
    Semantic,
    Syntax { reason: SyntaxReason },
}

/// Why Rust syntax supplies a fact that rust-analyzer did not answer.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SyntaxReason {
    FileOutsideLoadedProject,
    SemanticProviderNotReady,
    SemanticResponseOmitsFact,
}

/// The evidence source for every fact in a declaration.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DeclarationSources {
    pub name: FactSource,
    pub kind: FactSource,
    pub tags: FactSource,
    pub span: FactSource,
    pub signature: FactSource,
    pub detail: Option<FactSource>,
    pub exported: FactSource,
    pub lines: FactSource,
}

/// The evidence source for every fact about a re-export.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ReExportSources {
    pub name: FactSource,
    pub from: FactSource,
    pub original: FactSource,
    pub span: FactSource,
}
