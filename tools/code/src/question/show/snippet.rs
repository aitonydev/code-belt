//! `show` of a snippet: the outline of the source that a request gives in the language it names. No
//! file is read and no language server starts; the text goes to the syntax layer of that language.

use ait_core::Outcome;
use code_contract::{LanguageName, Refusal, SNIPPET_MAX_BYTES, Show, ShowAnswer, ShowOutcome};

use super::answer::refused;
use crate::syntax::formats::ParseFailure;
use crate::{shown, syntax};

/// The outline of the text of a snippet. The language is admitted first, then the text, then the
/// size of the text; a refusal names what was missing.
pub(super) fn show_snippet(language: &str, request: &Show) -> ShowOutcome {
    if request.hierarchy {
        return refused(Refusal::SymbolTargetRequired {});
    }
    let Some(language) = LanguageName::from_name(language) else {
        return refused(Refusal::UnknownLanguage {
            language: ait_core::redact::redact(language).text().to_owned(),
            known: LanguageName::ALL.to_vec(),
        });
    };
    let Some(text) = request.text.as_deref().filter(|text| !text.is_empty()) else {
        return refused(Refusal::SnippetTextRequired {});
    };
    if text.len() > SNIPPET_MAX_BYTES {
        return refused(Refusal::SnippetTooLarge {});
    }
    let outline = syntax::outline_of(language, text)
        .map_err(failure_words)
        .and_then(|outline| shown::snippet_outline(language, text, &outline));
    outline.map_or_else(
        |reason| refused(Refusal::SnippetNotRead { language, reason }),
        |(outline, gaps)| Outcome::settle(ShowAnswer::Snippet { outline }, 1, gaps),
    )
}

/// What went wrong with the text, in words, for a refusal.
fn failure_words(failure: ParseFailure) -> String {
    match failure {
        ParseFailure::Syntax => "the snippet could not be parsed".to_owned(),
        ParseFailure::UnknownSqlDialect(None) => {
            "no SQL dialect is declared: the snippet needs its -- dialect: line".to_owned()
        }
        ParseFailure::UnknownSqlDialect(Some(name)) => {
            format!(
                "unknown SQL dialect {}",
                ait_core::redact::redact(&name).text()
            )
        }
    }
}
