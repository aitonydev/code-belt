//! Evidence from `refs` and `uses` on a file or a named target within a file.

use ait_core::Outcome;
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::model::{NonEmptyEvidenceText, evidence_text};
use crate::{FrameworkUse, Gap, Limit, Origin, Refusal, Span, SymbolName, WorkspacePath};

/// An import from one workspace file to another.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ModuleEdge {
    pub from: Span,
    pub to: WorkspacePath,
    pub kind: ModuleEdgeKind,
    pub origin: Origin,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ModuleEdgeKind {
    Import,
    ReExport,
    DynamicImport,
    TypeOnly,
    /// A test starts the program whose root file this is.
    Launch,
}

/// A workspace file or a name addressed by its format. For a missing SQL target, `file` names
/// the migration containing the reference; for a resolved SQL target it names the declaration.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum FileTarget {
    File {
        file: WorkspacePath,
    },
    Anchor {
        file: WorkspacePath,
        #[serde(deserialize_with = "evidence_text")]
        #[specta(type = NonEmptyEvidenceText)]
        anchor: String,
    },
    CssCustomProperty {
        file: WorkspacePath,
        #[serde(deserialize_with = "evidence_text")]
        #[specta(type = NonEmptyEvidenceText)]
        name: String,
    },
    CssClass {
        file: WorkspacePath,
        #[serde(deserialize_with = "evidence_text")]
        #[specta(type = NonEmptyEvidenceText)]
        name: String,
    },
    CssId {
        file: WorkspacePath,
        #[serde(deserialize_with = "evidence_text")]
        #[specta(type = NonEmptyEvidenceText)]
        name: String,
    },
    CssKeyframes {
        file: WorkspacePath,
        #[serde(deserialize_with = "evidence_text")]
        #[specta(type = NonEmptyEvidenceText)]
        name: String,
    },
    SqlTable {
        file: WorkspacePath,
        #[serde(deserialize_with = "evidence_text")]
        #[specta(type = NonEmptyEvidenceText)]
        name: String,
    },
    SqlColumn {
        file: WorkspacePath,
        #[serde(deserialize_with = "evidence_text")]
        #[specta(type = NonEmptyEvidenceText)]
        table: String,
        #[serde(deserialize_with = "evidence_text")]
        #[specta(type = NonEmptyEvidenceText)]
        name: String,
    },
}

/// A use that a format resolves to a workspace file or a name in it.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FormatReference {
    pub from: Span,
    pub to: FileTarget,
    pub origin: Origin,
}

/// A use, from another file, of a declaration that the target file holds. A Go or Java file is
/// reached through what it declares, never by its path, so these are its incoming uses.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DeclarationUse {
    pub declaration: SymbolName,
    pub from: Span,
}

/// Incoming or outgoing evidence for the target, as selected by the operation.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FileAnswer {
    pub target: FileTarget,
    pub module_edges: Vec<ModuleEdge>,
    pub format_references: Vec<FormatReference>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub framework_uses: Vec<FrameworkUse>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub declaration_uses: Vec<DeclarationUse>,
    pub limits: Vec<Limit>,
    #[serde(deserialize_with = "evidence_text")]
    #[specta(type = NonEmptyEvidenceText)]
    pub snapshot: String,
}

impl FileAnswer {
    /// Whether the answer holds no incoming reference.
    #[must_use]
    pub const fn nothing_depends_on_the_target(&self) -> bool {
        self.module_edges.is_empty()
            && self.format_references.is_empty()
            && self.framework_uses.is_empty()
            && self.declaration_uses.is_empty()
    }
}

pub type FileOutcome = Outcome<FileAnswer, Gap, Refusal>;
