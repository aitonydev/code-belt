//! The places of a name in the text of a line: whole words, their columns, and the printed line.

use std::num::NonZeroU32;

use code_contract::{LineText, Position};

use super::occurrence::Occurrence;

/// The text of the line that an answer holds for the bytes `span` of `line`: each credential
/// replaced by its label first, then cut to a window
/// around the span. Every line of source in an answer is made here, so no form of the answer
/// holds a credential, and no window cuts a key so that the prefix that names it is lost. The two
/// sides of the span are redacted apart, so the span itself stays as the file spells it.
pub(crate) fn printed_line(line: &str, span: std::ops::Range<usize>) -> Result<LineText, String> {
    let (line, span) = between_returns(line, span);
    let (Some(before), Some(held), Some(after)) = (
        line.get(..span.start),
        line.get(span.clone()),
        line.get(span.end..),
    ) else {
        return LineText::around(line, span);
    };
    let whole = ait_core::redact::redact(line);
    if whole.found().is_empty() {
        return LineText::around(line, span);
    }
    let (before, after) = (
        ait_core::redact::redact(before),
        ait_core::redact::redact(after),
    );
    let start = before.text().len();
    let text = [before.text(), held, after.text()].concat();
    // A credential that runs through the span, such as a URL whose user is the name, is found on
    // neither side alone. Then the whole line is printed redacted, and the window is held at the
    // place where the two texts part, which is where the credential starts.
    if before.found().len() + after.found().len() < whole.found().len() || !ait_core::redact::redact(&text).found().is_empty() {
        let parted = text
            .char_indices()
            .zip(whole.text().chars())
            .find(|((_, split), whole)| split != whole)
            .map_or(start, |((at, _), _)| at.min(start))
            .min(whole.text().len());
        return LineText::around(whole.text(), parted..parted);
    }
    LineText::around(&text, start..start + held.len())
}

/// The part of a line around `span` that holds no carriage return, since a printed line holds none.
fn between_returns(line: &str, span: std::ops::Range<usize>) -> (&str, std::ops::Range<usize>) {
    let (Some(before), Some(after)) = (line.get(..span.start), line.get(span.end..)) else {
        return (line, span);
    };
    let start = before.rfind('\r').map_or(0, |at| at + 1);
    let end = after.find('\r').map_or(line.len(), |at| span.end + at);
    (&line[start..end], span.start - start..span.end - start)
}

/// Every place where the name stands as a whole word. One pass over each line gives all its
/// occurrences their two columns and the text of the line.
pub(super) fn occurrences_of(text: &str, name: &str) -> Vec<Occurrence> {
    let mut found = Vec::new();
    let mut line_start = 0;
    for (line_index, with_ending) in text.split_inclusive('\n').enumerate() {
        let line = with_ending.trim_end_matches(['\r', '\n']);
        found.extend(line_occurrences(line, line_index, line_start, name));
        line_start += with_ending.len();
    }
    found
}

/// A place in the text of one line: the number of the line from 0, and the byte of its start in
/// the text.
#[derive(Clone, Copy)]
struct LineAt {
    index: usize,
    start_byte: usize,
}

/// The occurrences of the name as a whole word in one line, with the counts of characters and of
/// UTF-16 units that lead to each: one pass over the line.
fn line_occurrences(line: &str, line_index: usize, line_start: usize, name: &str) -> Vec<Occurrence> {
    let at = LineAt { index: line_index, start_byte: line_start };
    let name_characters = name.chars().count();
    let name_utf16_units = name.encode_utf16().count();
    let mut found = Vec::new();
    let (mut counted_to, mut characters, mut utf16_units) = (0, 0, 0);
    for (start, _) in line.match_indices(name) {
        let end = start + name.len();
        let skipped = &line[counted_to..start];
        characters += skipped.chars().count();
        utf16_units += skipped.encode_utf16().count();
        if let Some(occurrence) = whole_word(line, at, start..end, (characters, utf16_units)) {
            found.push(occurrence);
        }
        characters += name_characters;
        utf16_units += name_utf16_units;
        counted_to = end;
    }
    found
}

/// The occurrence at the bytes `word` of `line`, when it stands as a whole word and every one of
/// its places can be named. `counts`: the characters and the UTF-16 units before it in the line.
fn whole_word(line: &str, at: LineAt, word: std::ops::Range<usize>, counts: (usize, usize)) -> Option<Occurrence> {
    let (characters, utf16_units) = counts;
    let before = line[..word.start].chars().next_back();
    let after = line[word.end..].chars().next();
    if before.is_some_and(continues_a_word) || after.is_some_and(continues_a_word) {
        return None;
    }
    // A place whose number does not fit the contract's u32 cannot be named, so it is not listed.
    let place = |number: usize| u32::try_from(number).ok().and_then(NonZeroU32::new);
    let name_characters = line[word.clone()].chars().count();
    Some(Occurrence {
        start_byte: at.start_byte + word.start,
        end_byte: at.start_byte + word.end,
        position: Position { line: place(at.index + 1)?, column: place(characters + 1)? },
        end_column: place(characters + 1 + name_characters)?,
        utf16_column: u32::try_from(utf16_units).ok()?,
        line_text: printed_line(line, word).ok()?,
        is_code: false,
        declares: false,
    })
}

/// All selected identifiers in one pass. Count columns incrementally even on
/// minified lines. The ordinary single-name reader owns the same placement rule.
pub(super) fn selected<'a>(
    text: &str,
    names: &std::collections::HashSet<&'a str>,
) -> std::collections::HashMap<&'a str, Vec<Occurrence>> {
    let mut found = std::collections::HashMap::<_, Vec<_>>::new();
    let mut start_byte = 0;
    for (index, with_ending) in text.split_inclusive('\n').enumerate() {
        let line = with_ending.trim_end_matches(['\r', '\n']);
        let at = LineAt { index, start_byte };
        let mut counts = (0, 0);
        let mut counted = 0;
        let mut next = 0;
        for part in line.split_inclusive(|c| !continues_a_word(c)) {
            let start = next;
            next += part.len();
            let word = part.trim_end_matches(|c| !continues_a_word(c));
            let Some(&name) = names.get(word) else {
                continue;
            };
            let skipped = &line[counted..start];
            counts.0 += skipped.chars().count();
            counts.1 += skipped.encode_utf16().count();
            counted = start;
            found
                .entry(name)
                .or_default()
                .extend(whole_word(line, at, start..start + word.len(), counts));
        }
        start_byte += with_ending.len();
    }
    found
}

pub(super) fn continues_a_word(character: char) -> bool {
    character == '_' || character == '$' || character.is_alphanumeric()
}
