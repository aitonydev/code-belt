//! Why a pattern or a rewrite rule is not admitted, with the message that names the fault.

use crate::model::LanguageName;

/// Why a pattern or a rewrite rule is not admitted.
#[derive(Clone, Debug, Eq, thiserror::Error, PartialEq)]
pub enum PatternError {
    #[error("the pattern is empty")]
    EmptyPattern,
    #[error("a pattern that holds a rule back is in another language than the rule: {}", .language.name())]
    UnlessLanguage { language: LanguageName },
    #[error("the selector is empty")]
    EmptySelector,
    #[error("{text:?} is not a capture name: use upper-case letters, digits and _, as in VALUE")]
    BadCapture { text: String },
    #[error("{text:?} is not a module path")]
    BadModule { text: String },
    #[error("the pattern has no capture ${capture} to require")]
    RequirementNotCaptured { capture: String },
    #[error("the capture ${capture} has two module requirements")]
    DuplicateRequirement { capture: String },
    #[error("the replacement uses ${capture}, which the pattern does not capture")]
    ReplacementUsesUncaptured { capture: String },
    #[error(
        "{} does not resolve imports, so a capture cannot require a module in it: only rust, typescript, javascript and python do",
        .language.name()
    )]
    RequirementUnsupported { language: LanguageName },
    #[error("only TypeScript and JavaScript support declaration-file requirements")]
    DeclarationRequirementUnsupported { language: LanguageName },
    #[error(
        "{} cannot hold a capture: its grammar reads a $NAME inside a statement as an error, so write the pattern without captures",
        .language.name()
    )]
    CapturesUnsupported { language: LanguageName },
}
