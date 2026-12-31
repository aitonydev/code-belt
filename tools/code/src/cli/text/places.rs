//! One list of places under its heading: the other occurrences and the implementations.

use code_contract::{LineText, Span, WorkspacePath};

use super::lines::line;

/// One list of places under its heading, with one line for each file. The list is in the order
/// of file and position. An empty list prints nothing: the first line says that it is empty.
pub(super) fn places<'a, T: Into<Option<&'a LineText>>>(
    text: &mut String,
    heading: &str,
    places: impl Iterator<Item = (&'a Span, Option<String>, T)>,
) {
    let mut file: Option<&WorkspacePath> = None;
    for (span, note, line_text) in places {
        if file.is_none() {
            line(text, heading);
        }
        if file != Some(span.file()) {
            line(text, &format!("  {}", span.file()));
            file = Some(span.file());
        }
        let note = note.map_or_else(String::new, |note| format!("[{note}]  "));
        let excerpt = line_text.into().map_or("", LineText::as_str).trim();
        let entry = format!("    {}  {note}{excerpt}", span.start());
        line(text, entry.trim_end());
    }
}
