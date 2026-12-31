//! The structural pattern that `match` and `change rewrite` admit: one text in one language,
//! with the captures whose resolution it requires. Both operations take it through this type, so
//! a search and a rewrite select the same spans.

mod error;
mod metavariable;
mod name;

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::model::LanguageName;

pub use error::PatternError;
pub use name::{CaptureName, CaptureRequirement, ModulePath};

use metavariable::{metavariable_spans, metavariables};

/// One structural pattern in one language. Its text names each capture as a metavariable, and
/// every requirement names a capture that the text holds. Construction refuses both faults.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", try_from = "PatternOnTheWire")]
pub struct Pattern {
    language: LanguageName,
    text: String,
    requires: Vec<CaptureRequirement>,
    #[serde(skip_serializing_if = "Option::is_none")]
    selector: Option<String>,
}

#[derive(Deserialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[specta(inline)]
struct PatternOnTheWire {
    language: LanguageName,
    text: String,
    #[serde(default)]
    requires: Vec<CaptureRequirement>,
    #[serde(default)]
    selector: Option<String>,
}

impl TryFrom<PatternOnTheWire> for Pattern {
    type Error = PatternError;
    fn try_from(wire: PatternOnTheWire) -> Result<Self, Self::Error> {
        let pattern = Self::new(wire.language, &wire.text, wire.requires)?;
        match wire.selector {
            Some(selector) => pattern.selecting(&selector),
            None => Ok(pattern),
        }
    }
}

impl Pattern {
    /// Admits a pattern. It refuses an empty text, a requirement on a name the text does not
    /// capture, and two requirements on one capture.
    pub fn new(language: LanguageName, text: &str, requires: Vec<CaptureRequirement>) -> Result<Self, PatternError> {
        if text.trim().is_empty() {
            return Err(PatternError::EmptyPattern);
        }
        if !requires.is_empty() && !reads_imports(language) {
            return Err(PatternError::RequirementUnsupported { language });
        }
        if requires.iter().any(|item| item.declaration)
            && !matches!(
                language,
                LanguageName::TypeScript | LanguageName::JavaScript
            )
        {
            return Err(PatternError::DeclarationRequirementUnsupported { language });
        }
        let captured = metavariables(text);
        if !captured.is_empty() && !holds_captures(language) {
            return Err(PatternError::CapturesUnsupported { language });
        }
        let mut seen = std::collections::HashSet::new();
        requires.iter().try_for_each(|requirement| {
            let name = requirement.capture.as_str();
            if !captured.contains(&name) {
                return Err(PatternError::RequirementNotCaptured { capture: name.to_owned() });
            }
            if !seen.insert(name) {
                return Err(PatternError::DuplicateRequirement { capture: name.to_owned() });
            }
            Ok(())
        })?;
        Ok(Self { language, text: text.to_owned(), requires, selector: None })
    }

    /// The pattern as a part of its text: the text is a whole piece of code that the language
    /// parses, and a match is only the node of the kind `selector` inside it. This is how a pattern
    /// reaches a place that is no statement on its own, such as a type (`type T = Schema<$X>`
    /// selected as `generic_type`).
    pub fn selecting(mut self, selector: &str) -> Result<Self, PatternError> {
        if selector.trim().is_empty() {
            return Err(PatternError::EmptySelector);
        }
        self.selector = Some(selector.trim().to_owned());
        Ok(self)
    }

    /// The kind of node that a match is, when the text is only the context of the pattern.
    pub fn selector(&self) -> Option<&str> {
        self.selector.as_deref()
    }

    pub const fn language(&self) -> LanguageName {
        self.language
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn requires(&self) -> &[CaptureRequirement] {
        &self.requires
    }

    /// The names of the captures that the text holds, in order of first appearance.
    pub fn captures(&self) -> Vec<&str> {
        metavariables(&self.text)
    }
}

/// A rewrite: each match of the pattern becomes the replacement text, with each `$NAME` of it
/// replaced by the text the capture matched. The replacement can use only the pattern's captures.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", try_from = "RewriteRuleOnTheWire")]
pub struct RewriteRule {
    pattern: Pattern,
    replacement: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    unless: Vec<Pattern>,
}

#[derive(Deserialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[specta(inline)]
struct RewriteRuleOnTheWire {
    pattern: Pattern,
    replacement: String,
    #[serde(default)]
    unless: Vec<Pattern>,
}

impl TryFrom<RewriteRuleOnTheWire> for RewriteRule {
    type Error = PatternError;
    fn try_from(wire: RewriteRuleOnTheWire) -> Result<Self, Self::Error> {
        Self::new(wire.pattern, wire.replacement)?.unless(wire.unless)
    }
}

impl RewriteRule {
    /// Admits a rewrite. It refuses a replacement that names a capture the pattern does not capture.
    pub fn new(pattern: Pattern, replacement: String) -> Result<Self, PatternError> {
        let captured = pattern.captures();
        for name in metavariables(&replacement) {
            if !captured.contains(&name) {
                return Err(PatternError::ReplacementUsesUncaptured { capture: name.to_owned() });
            }
        }
        Ok(Self { pattern, replacement, unless: Vec::new() })
    }

    /// The rule written only in a file where none of `patterns` matches: a rule that removes an
    /// import is held back while a use of it is left. The patterns share the rule's language.
    fn unless(mut self, patterns: Vec<Pattern>) -> Result<Self, PatternError> {
        let language = self.pattern.language();
        if patterns.iter().any(|held| held.language() != language) {
            return Err(PatternError::UnlessLanguage { language });
        }
        self.unless = patterns;
        Ok(self)
    }

    /// The patterns that hold the rule back in a file where one of them matches.
    pub fn held_back_by(&self) -> &[Pattern] {
        &self.unless
    }

    pub const fn pattern(&self) -> &Pattern {
        &self.pattern
    }

    /// The replacement with each `$NAME` written as the text that `bound` gives for it. When `bound`
    /// gives nothing for a name, the error is that name, and the caller leaves that match unwritten.
    pub fn expand<'text>(&self, bound: impl Fn(&str) -> Option<&'text str>) -> Result<String, String> {
        let mut out = String::with_capacity(self.replacement.len());
        let mut last = 0;
        for (range, name) in metavariable_spans(&self.replacement) {
            let text = bound(name).ok_or_else(|| name.to_owned())?;
            out.push_str(&self.replacement[last..range.start]);
            out.push_str(text);
            last = range.end;
        }
        out.push_str(&self.replacement[last..]);
        Ok(out)
    }
}

/// The languages whose imports name the module of a captured name: a requirement is admitted only
/// for these. The rest have no import that binds a name to a module.
const fn reads_imports(language: LanguageName) -> bool {
    matches!(
        language,
        LanguageName::Rust | LanguageName::TypeScript | LanguageName::JavaScript | LanguageName::Python
    )
}

/// The languages whose grammar admits a `$NAME` in a pattern. SQL does not: its parser reads the
/// `$` and the `µ` of a capture as an unexpected character, so no SQL pattern with a capture can
/// match anything.
const fn holds_captures(language: LanguageName) -> bool {
    !matches!(language, LanguageName::Sql)
}
