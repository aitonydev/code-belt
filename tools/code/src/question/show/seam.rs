//! The answer of `show` for the text of a file, read without any workspace index: the meaning of
//! every declaration is pending. The show key of the tests compares its outline with it.

use code_contract::{Refusal, Show, ShowAnswer};

use super::files::symbol_answer;
use super::{Subject, meaning};
use crate::{shown, syntax};

/// The answer of `show` for the text of its file, read without a workspace index.
pub(crate) fn show_text(request: &Show, text: &str) -> Result<ShowAnswer, Refusal> {
    let subject =
        Subject::of(&request.target).ok_or_else(|| Refusal::ShowTargetNotSupported { selector: request.target.clone() })?;
    let file = subject.file;
    let outline = syntax::outline::outline(text, file)
        .ok_or_else(|| Refusal::TargetFileNotRead { file: file.clone(), reason: "the file could not be parsed".to_owned() })?;
    if let Some(name) = subject.name {
        return symbol_answer(subject, name, text, &outline);
    }
    let file_outline = shown::Text::new(file, text)
        .file_outline(&outline)
        .map_err(|reason| Refusal::TargetFileNotRead { file: file.clone(), reason })?;
    Ok(
        ShowAnswer::File {
            meaning: meaning::pending(&file_outline),
            outline: file_outline,
            validation: Vec::new(),
            next: None,
        },
    )
}
