//! The request of `show` from its command line: the file or symbol that the target names, or the
//! snippet that standard input gives. The snippet is read with a bound, so a longer one is refused
//! by its size without being read whole.

use code_contract::{LanguageName, Refusal, SNIPPET_MAX_BYTES, Selector, Show, ShowOutcome, SymbolName, WorkspacePath};

use super::grammar::Shown;
use super::stdin_text;

/// The request that the command line gives. `Err` is the outcome of a snippet that standard input
/// does not give.
pub(super) fn show_request(shown: &Shown) -> Result<Show, Box<ShowOutcome>> {
    match &shown.target {
        // The command line requires a target unless `--stdin` is given, and refuses both at once,
        // so a request without a target is a snippet.
        Some((file, name)) if !shown.stdin => Ok(target_request(file, name.as_ref(), shown)),
        _ => {
            snippet(shown.language.as_deref().unwrap_or_default()).map_err(|refusal| Box::new(ShowOutcome::Refused { refusal }))
        }
    }
}

/// The request of a file or of a symbol. A line of a file names no declaration, so it is dropped.
fn target_request(file: &WorkspacePath, name: Option<&SymbolName>, shown: &Shown) -> Show {
    let target = match name {
        Some(name) => Selector::Symbol { file: file.clone(), name: name.clone(), line: shown.line },
        None => Selector::File { file: file.clone() },
    };
    Show {
        target,
        text: None,
        hierarchy: shown.hierarchy,
        budget: shown.budget,
        after_line: None,
        after_file: None,
        continuation: None,
    }
}

/// The snippet that standard input gives, in `language`.
fn snippet(language: &str) -> Result<Show, Refusal> {
    let text = stdin_text::read(SNIPPET_MAX_BYTES).map_err(|fault| match fault {
        stdin_text::Fault::TooLarge => Refusal::SnippetTooLarge {},
        other => unread(language, other.to_string()),
    })?;
    Ok(Show {
        target: Selector::Snippet { language: language.to_owned() },
        text: Some(text),
        hierarchy: false,
        budget: None,
        after_line: None,
        after_file: None,
        continuation: None,
    })
}

/// The refusal of a snippet that standard input does not give. An unknown language is named first,
/// as `show` names it.
fn unread(language: &str, reason: String) -> Refusal {
    match LanguageName::from_name(language) {
        Some(language) => Refusal::SnippetNotRead { language, reason },
        None => Refusal::UnknownLanguage { language: language.to_owned(), known: LanguageName::ALL.to_vec() },
    }
}
