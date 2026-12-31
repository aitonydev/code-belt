//! The inlined meaning of a declaration: what the index holds of its references and of its
//! implementations. Each group is labelled with its freshness, so that an answer never presents an
//! old fact as current.

use serde::{Deserialize, Serialize};
use specta::Type;

use super::outline::ShownDeclaration;
use crate::model::{FileRole, Freshness, Origin, Span, SymbolName};

/// One top-level declaration of a file, with the meaning that the index holds of it.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct InlinedDeclaration {
    pub name: SymbolName,
    pub declaration: ShownDeclaration,
    pub meaning: InlinedMeaning,
}

/// The meaning that the index holds of one declaration. A pending meaning has no rows; its `next`
/// of the answer asks the language provider live. An inlined fact is never a yes: `can-delete`
/// asks the provider.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct InlinedMeaning {
    pub freshness: Freshness,
    /// Each reference, in the order of file and position.
    pub references: Vec<InlinedReference>,
    /// Each declaration that implements or overrides the declaration.
    pub implementations: Vec<Span>,
    /// The program that said it. Left out while the meaning is pending.
    pub origin: Option<Origin>,
}

/// One place that refers to a declaration, with the role of its file and, when the place is in
/// a declaration, the name of that declaration.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct InlinedReference {
    pub span: Span,
    pub role: FileRole,
    pub holder: Option<SymbolName>,
}
