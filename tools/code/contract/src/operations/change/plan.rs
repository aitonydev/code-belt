//! The plan of a change: its text edits and file transitions, every existing file they rest on
//! with the digest that was read, and the provider that computed them. A plan is data:
//! `change apply` takes one back and admits it again.

use std::num::NonZeroU32;

use serde::{Deserialize, Deserializer, Serialize};
use specta::Type;

use crate::model::{Gap, Position, Provider, Selector, Span, WorkspacePath, range_accessors};
use crate::operations::matching::{Pattern, RewriteRule};

/// The replacement range of one edit. An empty range inserts at its position.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Type)]
#[serde(rename_all = "camelCase", try_from = "EditRangeOnTheWire")]
pub struct EditRange {
    file: WorkspacePath,
    start: Position,
    end: Position,
}

impl EditRange {
    /// Admits a range whose end is at or after its start. Equal endpoints insert text.
    pub fn new(file: WorkspacePath, start: Position, end: Position) -> Result<Self, String> {
        if end < start {
            return Err(format!(
                "an edit range in {file} ends at {end}, before its start at {start}"
            ));
        }
        Ok(Self { file, start, end })
    }

    range_accessors!();
}

impl From<Span> for EditRange {
    fn from(span: Span) -> Self {
        Self { file: span.file().clone(), start: span.start(), end: span.end() }
    }
}

impl std::fmt::Display for EditRange {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(out, "{}:{}-{}", self.file, self.start, self.end)
    }
}

#[derive(Deserialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[specta(inline)]
struct EditRangeOnTheWire {
    file: WorkspacePath,
    start: Position,
    end: Position,
}

impl TryFrom<EditRangeOnTheWire> for EditRange {
    type Error = String;

    fn try_from(wire: EditRangeOnTheWire) -> Result<Self, Self::Error> {
        Self::new(wire.file, wire.start, wire.end)
    }
}

/// The replacement of an edit range of one source file by new text.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Edit {
    pub span: EditRange,
    pub new_text: String,
}

/// An existing file that a plan reads or edits, with the digest of its bytes at preview time. The
/// digest is the BLAKE3 hash of the file's bytes, in lowercase hexadecimal.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlannedFile {
    pub file: WorkspacePath,
    pub digest: String,
}

/// Permission bits to assign to a file that a change creates.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Type)]
#[serde(transparent)]
pub struct FileMode(u32);

impl FileMode {
    /// Admits Unix permission and special bits, excluding file-type bits.
    pub const fn new(bits: u32) -> Option<Self> {
        if bits & !0o7777 == 0 {
            Some(Self(bits))
        } else {
            None
        }
    }

    /// The permission and special bits of this mode.
    pub const fn bits(self) -> u32 {
        self.0
    }
}

impl<'de> Deserialize<'de> for FileMode {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let bits = u32::deserialize(deserializer)?;
        Self::new(bits).ok_or_else(|| serde::de::Error::custom("file mode exceeds 0o7777"))
    }
}

/// A change to a file's presence or workspace path, alongside its text edits.
#[derive(Clone, Debug, Deserialize, Eq, Hash, PartialEq, Serialize, Type)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum FileChange {
    /// Adds a new UTF-8 file with the requested permission bits.
    Create {
        file: WorkspacePath,
        contents: String,
        mode: FileMode,
    },
    /// Removes an existing file after checking its live references.
    Delete { file: WorkspacePath },
    /// Renames an existing file to a path that must be absent.
    Rename {
        from: WorkspacePath,
        to: WorkspacePath,
    },
}

/// The edits of a change, in the order of file and position, on the files they were computed on.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ChangePlan {
    pub edits: Vec<Edit>,
    /// Effective replacements per rewrite rule, in request order, including rules that changed nothing.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rewrite_counts: Vec<RewriteCount>,
    /// Module names that a file computes when it runs, so no file is known for them. None of these
    /// files spells the moved file or its folder; a file that does is a gap instead.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub not_followed: Vec<Gap>,
    /// What still spells the old name after a rename: comments, strings, documents and files of
    /// other languages. None is edited, because only a reader can tell which of them mean the symbol.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mentions: Option<Mentions>,
    /// File-presence and path changes, each with its own live precondition.
    #[serde(default)]
    pub file_changes: Vec<FileChange>,
    /// The move source and every file that the edits touch, in order, with their digests.
    pub files: Vec<PlannedFile>,
    /// Names the state of those files before the change.
    pub snapshot: String,
    pub provider: Provider,
    /// The question to ask again before applying. Older plans can be read but cannot be applied.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub intent: Option<ChangeIntent>,
}

/// The lines that spell a name, as the files stood before the change.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum Mentions {
    /// Every one of them, by file.
    Listed { files: Vec<MentioningFile> },
    /// How many there are, for a name so common that a list of them would tell nothing.
    Counted { lines: NonZeroU32 },
}

/// The lines of one file that spell a name, each once and in order.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MentioningFile {
    pub file: WorkspacePath,
    pub lines: Vec<NonZeroU32>,
}

/// The effective replacements of one rewrite rule, accumulated across settling passes.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RewriteCount {
    /// Zero-based position in the request, with the first pattern at zero.
    pub rule: u32,
    /// Replacements made in memory, excluding unchanged matches and held-back files.
    pub replacements: u32,
    /// Distinct files changed by this rule, in workspace-path order.
    pub files: Vec<WorkspacePath>,
}

/// The request that produced a plan, without permission to write.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum ChangeIntent {
    Move {
        from: WorkspacePath,
        to: WorkspacePath,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        accept_gaps: bool,
    },
    Rename {
        target: Selector,
        new_name: String,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        accept_gaps: bool,
    },
    Replace {
        target: Selector,
        text: String,
    },
    Batch {
        edits: Vec<super::batch::BatchEdit>,
    },
    Delete {
        target: Selector,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        accept_gaps: bool,
    },
    Rewrite {
        pattern: Pattern,
        replacement: String,
        scope: Option<WorkspacePath>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        rules: Vec<RewriteRule>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        settle: bool,
    },
    RewriteFile {
        file: WorkspacePath,
        scope: Option<WorkspacePath>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        settle: bool,
    },
    Action {
        span: Span,
        action: String,
    },
    Imports {
        file: WorkspacePath,
    },
}

#[cfg(test)]
mod edit_range_tests {
    use std::num::NonZeroU32;

    use serde_json::json;

    use super::{Edit, EditRange};
    use crate::{Position, WorkspacePath};

    fn position(line: u32, column: u32) -> Position {
        Position {
            line: NonZeroU32::new(line).expect("a positive line"),
            column: NonZeroU32::new(column).expect("a positive column"),
        }
    }

    #[test]
    fn an_empty_edit_range_is_an_insertion_point() {
        let file = WorkspacePath::parse("src/lib.rs").expect("a source file");
        let at = position(10, 1);
        let range = EditRange::new(file.clone(), at, at).expect("an empty insertion range");
        assert_eq!(range.file, file);
        assert_eq!(range.start, range.end);
    }

    #[test]
    fn a_nonempty_edit_range_keeps_its_half_open_endpoints() {
        let file = WorkspacePath::parse("src/lib.rs").expect("a source file");
        let start = position(10, 1);
        let end = position(10, 5);
        let range = EditRange::new(file, start, end).expect("a replacement range");
        assert_eq!(range.start, start);
        assert_eq!(range.end, end);
    }

    #[test]
    fn an_edit_range_refuses_an_end_before_its_start() {
        let file = WorkspacePath::parse("src/lib.rs").expect("a source file");
        let error = EditRange::new(file, position(2, 1), position(1, 1)).unwrap_err();
        assert!(error.contains("before its start"));
    }

    #[test]
    fn an_empty_edit_range_keeps_the_existing_wire_key() {
        let edit: Edit = serde_json::from_value(json!({
            "span": {
                "file": "src/lib.rs",
                "start": { "line": 10, "column": 1 },
                "end": { "line": 10, "column": 1 }
            },
            "newText": "fn extracted() {}\n"
        }))
        .expect("an insertion edit");
        let wire = serde_json::to_value(edit).expect("the edit wire value");
        assert_eq!(wire["span"]["start"], wire["span"]["end"]);
        assert!(wire.get("range").is_none());
    }
}
