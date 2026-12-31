//! The outline of a snippet: text in one language that a request gives, read by the syntax reader of
//! that language. A snippet has no file, so no file is read and no language server starts.

use code_contract::LanguageName;
use oxc::span::SourceType;

use super::formats::{Format, ParseFailure};
use super::outline::{self, Outline, Unread};
use super::{bash, rust};

/// The outline of the text of a snippet in `language`. `Err` names why the text is not read.
pub(crate) fn outline_of(language: LanguageName, text: &str) -> Result<Outline, ParseFailure> {
    let outline = match language {
        LanguageName::TypeScript => outline::script(text, SourceType::ts()),
        LanguageName::JavaScript => outline::script(text, SourceType::mjs().with_jsx(true)),
        LanguageName::Python | LanguageName::Go | LanguageName::Java | LanguageName::Ruby => {
            outline::tree_outline(language, text)
        }
        LanguageName::Bash => bash::outline(text),
        LanguageName::Rust => rust::outline::outline(text),
        LanguageName::Html
        | LanguageName::Css
        | LanguageName::Sql
        | LanguageName::Json
        | LanguageName::Yaml
        | LanguageName::Markdown => return from_format(language, text),
    };
    outline.ok_or(ParseFailure::Syntax)
}

/// The outline of a text in a format that the formats of the syntax layer read. Each part of the
/// text that the format does not read is named, so that the outline says what it leaves out.
fn from_format(language: LanguageName, text: &str) -> Result<Outline, ParseFailure> {
    let format = Format::from_language(language).ok_or(ParseFailure::Syntax)?;
    let document = format.parse(text)?;
    let unread = document
        .unread
        .iter()
        .map(|part| Unread { at: part.at.clone(), reason: part.reason.clone() })
        .chain(
            document
                .unparsed_injections
                .iter()
                .filter(|gap| gap.hides_declarations())
                .map(|gap| Unread { at: gap.at.clone(), reason: format!("embedded {} is not parsed", gap.language) }),
        )
        .collect();
    Ok(Outline { unread, ..document.outline(text) })
}
