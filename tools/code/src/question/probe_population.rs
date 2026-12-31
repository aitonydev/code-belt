//! The place of a probe's site in the text of its file.

use code_contract::{LineText, Span};

use crate::{shown, workspace};

pub(crate) fn place(view: &shown::Text<'_>, text: &str, start: usize, end: usize) -> Result<(Span, LineText), String> {
    let span = view.span(start, end)?;
    let occurrence = workspace::occurrence_at(text, start, end)?;
    Ok((span, occurrence.line_text))
}
