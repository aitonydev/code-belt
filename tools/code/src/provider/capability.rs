//! The capabilities that a language server advertises in its answer to the first request. A
//! question asks a server only for a capability that its answer offers, so a server without one
//! is named as unavailable and is never sent the request.

use lsp_types::{CodeActionProviderCapability, DefinitionOptions, OneOf};
use serde::{Deserialize, Serialize};

/// The part of the first answer that Code Belt reads. The protocol version that Code Belt uses has no typed
/// field for the type hierarchy, so the entry is read as the protocol writes it.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Advertised {
    #[serde(default, rename = "definitionProvider")]
    definition: Option<OneOf<bool, DefinitionOptions>>,
    #[serde(
        default,
        rename = "implementationProvider",
        deserialize_with = "offered"
    )]
    implementation: bool,
    #[serde(default, rename = "typeHierarchyProvider")]
    type_hierarchy: Option<OneOf<bool, serde_json::Value>>,
    #[serde(default, rename = "codeActionProvider")]
    code_action: Option<CodeActionProviderCapability>,
    #[serde(default, rename = "diagnosticProvider", deserialize_with = "offered")]
    diagnostic: bool,
    #[serde(default)]
    experimental: Option<serde_json::Value>,
    #[serde(
        default,
        rename = "workspace",
        deserialize_with = "renames_files",
        skip_serializing
    )]
    file_rename: bool,
}

impl Advertised {
    pub(super) fn offers_source_definition(&self) -> bool {
        self.experimental
            .as_ref()
            .and_then(|value| value.get("customSourceDefinitionProvider"))
            .and_then(serde_json::Value::as_bool)
            == Some(true)
    }

    /// Whether the answer offers implementation navigation: anything but `false` or nothing.
    pub(super) const fn offers_implementation(&self) -> bool {
        self.implementation
    }

    pub(super) const fn offers_definition(&self) -> bool {
        matches!(self.definition, Some(OneOf::Left(true) | OneOf::Right(_)))
    }

    /// Whether the answer offers the type hierarchy: a `true`, or an options object. A `false` and
    /// an absent entry are not offered.
    pub(crate) const fn offers_type_hierarchy(&self) -> bool {
        matches!(
            self.type_hierarchy,
            Some(OneOf::Left(true) | OneOf::Right(_))
        )
    }

    /// Whether the server answers a request for a document's diagnostics (pull diagnostics).
    pub(super) const fn offers_diagnostics(&self) -> bool {
        self.diagnostic
    }

    /// Whether the answer offers the edits that renaming a file needs (`willRename`).
    pub(super) const fn offers_file_rename(&self) -> bool {
        self.file_rename
    }

    /// The kinds of action the server lists. A server that keeps a kind back unless it is asked
    /// for (the source actions of tsrs) offers it when these are asked for.
    pub(super) fn code_action_kinds(&self) -> Option<Vec<lsp_types::CodeActionKind>> {
        match &self.code_action {
            Some(CodeActionProviderCapability::Options(options)) => options.code_action_kinds.clone(),
            _ => None,
        }
    }

    pub(crate) const fn offers_code_actions(&self) -> bool {
        matches!(
            self.code_action,
            Some(CodeActionProviderCapability::Simple(true) | CodeActionProviderCapability::Options(_))
        )
    }
}

/// Reads a capability entry as offered when it is `true` or an options object.
fn offered<'de, D: serde::Deserializer<'de>>(entry: D) -> Result<bool, D::Error> {
    let entry = Option::<serde_json::Value>::deserialize(entry)?;
    Ok(entry.is_some_and(|entry| entry != serde_json::Value::Bool(false)))
}

/// Reads the workspace entry as offering file renames when it registers `willRename`.
fn renames_files<'de, D: serde::Deserializer<'de>>(entry: D) -> Result<bool, D::Error> {
    let entry = Option::<serde_json::Value>::deserialize(entry)?;
    Ok(entry
        .as_ref()
        .and_then(|value| value.pointer("/fileOperations/willRename"))
        .is_some_and(serde_json::Value::is_object))
}

#[cfg(test)]
#[path = "capability_tests.rs"]
mod tests;
