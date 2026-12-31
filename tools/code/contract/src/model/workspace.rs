use serde::{Deserialize, Serialize};
use specta::Type;
use std::fmt;
use std::num::NonZeroU32;

/// A path from the root of the workspace, with `/` between its parts. It cannot leave the root.
///
/// A request names files with this type, so a request can select inside the workspace and can
/// never add a location to it.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(try_from = "String", into = "String")]
pub struct WorkspacePath(String);

/// Why a text is not a path inside the workspace.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum WorkspacePathError {
    /// The text is empty.
    Empty,
    /// The text starts at the root of the file system.
    Absolute,
    /// The text holds a backslash or a NUL character.
    ForbiddenCharacter,
    /// A part is empty, `.` or `..`.
    ForbiddenPart,
}

impl fmt::Display for WorkspacePathError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str(match self {
            Self::Empty => "a path inside the workspace is not empty",
            Self::Absolute => "a path inside the workspace does not start with /",
            Self::ForbiddenCharacter => "a path inside the workspace holds no backslash and no NUL character",
            Self::ForbiddenPart => "a path inside the workspace has no empty part and no part . or ..",
        })
    }
}

impl std::error::Error for WorkspacePathError {}

impl WorkspacePath {
    /// Reads a path inside the workspace, or says why the text is not one.
    pub fn parse(text: &str) -> Result<Self, WorkspacePathError> {
        if text.is_empty() {
            return Err(WorkspacePathError::Empty);
        }
        if text.starts_with('/') {
            return Err(WorkspacePathError::Absolute);
        }
        if text.contains(['\\', '\0']) {
            return Err(WorkspacePathError::ForbiddenCharacter);
        }
        if text
            .split('/')
            .any(|part| part.is_empty() || part == "." || part == "..")
        {
            return Err(WorkspacePathError::ForbiddenPart);
        }
        Ok(Self(text.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for WorkspacePath {
    type Error = WorkspacePathError;
    fn try_from(text: String) -> Result<Self, Self::Error> {
        Self::parse(&text)
    }
}

impl From<WorkspacePath> for String {
    fn from(path: WorkspacePath) -> Self {
        path.0
    }
}

impl fmt::Display for WorkspacePath {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str(&self.0)
    }
}

/// One place in a source file. Lines and columns start at 1. A column counts characters
/// (Unicode scalar values), and not bytes and not UTF-16 units.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Type, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Position {
    #[specta(type = ait_core::PositiveU32)]
    pub line: NonZeroU32,
    #[specta(type = ait_core::PositiveU32)]
    pub column: NonZeroU32,
}

impl fmt::Display for Position {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(out, "{}:{}", self.line, self.column)
    }
}

/// A stretch of one source file, from `start` up to `end`. The end is the first place after it.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "camelCase", try_from = "SpanOnTheWire")]
pub struct Span {
    file: WorkspacePath,
    start: Position,
    end: Position,
}

/// The three places of a range in one file: its file, its start and its end. Each range type
/// that has these fields reads them through this one definition.
macro_rules! range_accessors {
    () => {
        pub const fn file(&self) -> &WorkspacePath {
            &self.file
        }

        pub const fn start(&self) -> Position {
            self.start
        }

        /// The first place after the range.
        pub const fn end(&self) -> Position {
            self.end
        }
    };
}
pub(crate) use range_accessors;

impl Span {
    /// Admits a span. It refuses one that ends at or before its start: such a span holds no
    /// character, so it can name no occurrence.
    pub fn new(file: WorkspacePath, start: Position, end: Position) -> Result<Self, String> {
        if end <= start {
            return Err(format!(
                "a span in {file} ends at {end}, which is not after its start at {start}"
            ));
        }
        Ok(Self { file, start, end })
    }

    range_accessors!();
}

impl fmt::Display for Span {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(out, "{}:{}", self.file, self.start)
    }
}

/// The wire form of [`Span`], before its rule is checked.
#[derive(Deserialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[specta(inline)]
struct SpanOnTheWire {
    file: WorkspacePath,
    start: Position,
    end: Position,
}

impl TryFrom<SpanOnTheWire> for Span {
    type Error = String;
    fn try_from(wire: SpanOnTheWire) -> Result<Self, Self::Error> {
        Self::new(wire.file, wire.start, wire.end)
    }
}
