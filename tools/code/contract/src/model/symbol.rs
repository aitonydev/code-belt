use super::refusal::Refusal;
use super::workspace::{Position, WorkspacePath};
use serde::{Deserialize, Serialize};
use specta::Type;
use std::fmt;
use std::num::NonZeroU32;

/// The name of a symbol inside the file that declares it, from the outermost holder inwards:
/// `send` is `["send"]`, and the method `send` of the class `Mailer` is `["Mailer", "send"]`.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(try_from = "Vec<String>", into = "Vec<String>")]
pub struct SymbolName(Vec<String>);

impl SymbolName {
    /// Admits a name. It has at least one part, and a part is not empty and holds no space, no
    /// control character and no `.`: a point separates two parts when a person writes the name.
    pub fn new(parts: Vec<String>) -> Result<Self, String> {
        let well_formed = |part: &String| {
            !part.is_empty()
                && !part
                    .chars()
                    .any(|c| c.is_whitespace() || c.is_control() || c == '.')
        };
        if parts.is_empty() || !parts.iter().all(well_formed) {
            return Err(
                "the name of a symbol has at least one part, and a part is not empty and holds no space and no point"
                    .to_owned(),
            );
        }
        Ok(Self(parts))
    }

    /// The parts of the name. Never empty.
    pub fn parts(&self) -> &[String] {
        &self.0
    }
}

impl TryFrom<Vec<String>> for SymbolName {
    type Error = String;
    fn try_from(parts: Vec<String>) -> Result<Self, Self::Error> {
        Self::new(parts)
    }
}

impl From<SymbolName> for Vec<String> {
    fn from(name: SymbolName) -> Self {
        name.0
    }
}

impl fmt::Display for SymbolName {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str(&self.0.join("."))
    }
}

/// What a request points at. It resolves to exactly one target, or the request is refused.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum Selector {
    /// A symbol, by its name in the file that declares it. A person writes `src/mail.ts#Mailer.send`.
    Symbol {
        file: WorkspacePath,
        name: SymbolName,
        /// The line of the declaration that is meant. Left out: the file must declare the name
        /// once, or the request is refused with every declaration.
        #[specta(type = Option<ait_core::PositiveU32>)]
        line: Option<NonZeroU32>,
    },
    /// One position in a file, such as `src/mail.ts:12:9`.
    Place { file: WorkspacePath, at: Position },
    /// A whole file.
    File { file: WorkspacePath },
    /// An anchor in a document, such as `docs/plan.md#sessions`.
    Anchor { file: WorkspacePath, anchor: String },
    /// A range of lines in a file, with both endpoints included.
    #[serde(deserialize_with = "selected_line_span")]
    #[specta(type = SelectedLineSpanOnTheWire)]
    Span {
        file: WorkspacePath,
        first: NonZeroU32,
        last: NonZeroU32,
    },
    /// A folder within the workspace.
    Folder { folder: WorkspacePath },
    /// Source supplied by the caller in the language that this names. `show` admits the name to a
    /// [`LanguageName`], and refuses a name that Code Belt does not read.
    Snippet { language: String },
}

#[derive(Deserialize, Type)]
#[serde(deny_unknown_fields)]
#[specta(inline)]
struct SelectedLineSpanOnTheWire {
    file: WorkspacePath,
    #[specta(type = ait_core::PositiveU32)]
    first: NonZeroU32,
    #[specta(type = ait_core::PositiveU32)]
    last: NonZeroU32,
}

fn selected_line_span<'de, D: serde::Deserializer<'de>>(input: D) -> Result<(WorkspacePath, NonZeroU32, NonZeroU32), D::Error> {
    let span = SelectedLineSpanOnTheWire::deserialize(input)?;
    if span.first > span.last {
        return Err(serde::de::Error::custom(
            "the first line must not follow the last line",
        ));
    }
    Ok((span.file, span.first, span.last))
}

impl Selector {
    /// Admits a selector for an operation that requires a symbol.
    pub const fn symbol(&self) -> Result<(&WorkspacePath, &SymbolName, Option<NonZeroU32>), Refusal> {
        if let Self::Symbol { file, name, line } = self {
            Ok((file, name, *line))
        } else {
            Err(Refusal::SymbolTargetRequired {})
        }
    }

    /// The kind of target in words, for a refusal that names it.
    #[must_use]
    pub const fn words(&self) -> &'static str {
        match self {
            Self::Symbol { .. } => "a symbol",
            Self::Place { .. } => "a position",
            Self::File { .. } => "a file",
            Self::Anchor { .. } => "an anchor",
            Self::Span { .. } => "a line span",
            Self::Folder { .. } => "a folder",
            Self::Snippet { .. } => "a snippet",
        }
    }
}
