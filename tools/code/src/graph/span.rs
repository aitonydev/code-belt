//! Spans of module edges: a byte range of a file becomes the lines and columns that the answer
//! names. A byte range outside the text is a failed answer, never a guessed position.

use std::ops::Range;

use code_contract::Span;

use crate::question::{Ending, answer_failed};
use crate::shown::Text;

pub(super) fn span(text: &Text<'_>, at: &Range<usize>) -> Result<Span, Ending> {
    text.span(at.start, at.end).map_err(answer_failed)
}
