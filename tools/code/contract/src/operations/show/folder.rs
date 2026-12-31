//! One entry of a folder's outline: a source file, what it is for, and its declarations.

use serde::{Deserialize, Serialize};
use specta::Type;

use super::meaning::InlinedDeclaration;
use super::outline::Outlined;
use crate::Next;
use crate::model::{FileRole, Freshness, WorkspacePath};

/// One source file of a folder, with its top-level declarations, and the freshness of the facts
/// it gives: `fresh` when the index holds its digest, `live` when it was read now.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FolderEntry {
    pub file: WorkspacePath,
    pub role: FileRole,
    pub freshness: Freshness,
    pub declarations: Vec<Outlined>,
    /// The full reference and implementation lists that fit the remaining folder budget.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub meaning: Vec<InlinedDeclaration>,
    /// Continue with this file when some of its meaning did not fit in the folder answer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next: Option<Next>,
}
