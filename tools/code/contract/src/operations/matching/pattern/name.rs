//! The names that a pattern and its requirements are written with: a capture name such as `VALUE`
//! for `$VALUE`, and the module that a capture must resolve to.

use serde::{Deserialize, Serialize};
use specta::Type;

use super::error::PatternError;
use super::metavariable::is_metavariable;

/// The name of a capture: a metavariable of a pattern without its `$`, so `VALUE` for `$VALUE`.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(try_from = "String", into = "String")]
pub struct CaptureName(String);

impl CaptureName {
    /// Admits a capture name: an upper-case letter, then upper-case letters, digits or `_`.
    pub fn parse(text: &str) -> Result<Self, PatternError> {
        if is_metavariable(text) {
            Ok(Self(text.to_owned()))
        } else {
            Err(PatternError::BadCapture { text: text.to_owned() })
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for CaptureName {
    type Error = PatternError;
    fn try_from(text: String) -> Result<Self, Self::Error> {
        Self::parse(&text)
    }
}

impl From<CaptureName> for String {
    fn from(name: CaptureName) -> Self {
        name.0
    }
}

/// The required module of a capture: a workspace declaration file for TypeScript and JavaScript,
/// or the import spelling for a language that only resolves imports in the current file.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(try_from = "String", into = "String")]
pub struct ModulePath(String);

impl ModulePath {
    const LONGEST: usize = 200;

    /// Admits a module path of letters, digits and `_ : / . - @`, at most 200 bytes long.
    pub fn parse(text: &str) -> Result<Self, PatternError> {
        let allowed = |c: char| c.is_ascii_alphanumeric() || "_:/.-@".contains(c);
        if text.is_empty() || text.len() > Self::LONGEST || !text.chars().all(allowed) {
            return Err(PatternError::BadModule { text: text.to_owned() });
        }
        Ok(Self(text.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for ModulePath {
    type Error = PatternError;
    fn try_from(text: String) -> Result<Self, Self::Error> {
        Self::parse(&text)
    }
}

impl From<ModulePath> for String {
    fn from(module: ModulePath) -> Self {
        module.0
    }
}

/// A capture of a pattern that must resolve to a module. A match whose capture resolves to
/// another module is not a match; a capture that cannot be resolved is a gap.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CaptureRequirement {
    pub capture: CaptureName,
    pub module: ModulePath,
    /// Use a workspace declaration file rather than the source import spelling.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub declaration: bool,
}
