use super::symbol::SymbolName;
use super::workspace::WorkspacePath;
use serde::{Deserialize, Serialize};
use specta::Type;
use std::num::NonZeroU32;

/// An expression for one Git revision. Git resolves it within the admitted repository.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(try_from = "String", into = "String")]
pub struct GitRevision(String);

impl GitRevision {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for GitRevision {
    type Error = &'static str;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        if text.is_empty() || text.starts_with('-') || text.chars().any(char::is_control) {
            return Err("a Git revision is nonempty, holds no control character and does not start with -");
        }
        Ok(Self(text))
    }
}

impl From<GitRevision> for String {
    fn from(revision: GitRevision) -> Self {
        revision.0
    }
}

/// The changes a caller asks Code Belt to examine.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum ChangeSet {
    /// What Git has staged.
    Staged {},
    /// Changes between two Git revisions.
    Range {
        base: GitRevision,
        head: GitRevision,
    },
    /// Changes selected by workspace path.
    Files { files: Vec<WorkspacePath> },
    /// A symbol that is changed, selected by its name in the file that declares it. Reach asks
    /// which files refer to it.
    Symbol {
        file: WorkspacePath,
        name: SymbolName,
        /// The line of the declaration that is meant. Left out: the file must declare the name
        /// once, or the request is refused with every declaration.
        #[specta(type = Option<ait_core::PositiveU32>)]
        line: Option<NonZeroU32>,
    },
}
