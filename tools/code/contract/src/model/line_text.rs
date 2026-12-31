use serde::{Deserialize, Serialize};
use specta::Type;
use std::fmt;

/// The text of the line where a span starts, without its line ending.
///
/// One line of a bundle can hold megabytes, and an answer repeats the line for each occurrence
/// on it. So this text has at most 240 characters. A longer line is cut to a window around the
/// span, and `…` stands at each end that was cut.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(try_from = "String", into = "String")]
pub struct LineText(String);

impl LineText {
    /// The most characters that the text of one line holds.
    pub const MAX: usize = 240;
    const CUT: char = '…';

    /// Admits a text. It refuses a text with a line ending, and a text that is too long.
    pub fn new(text: String) -> Result<Self, String> {
        if text.contains(['\n', '\r']) {
            return Err("the text of a line holds no line ending".to_owned());
        }
        if !Self::fits(&text) {
            return Err(format!(
                "the text of a line has at most {} characters; a longer line is cut around its span",
                Self::MAX
            ));
        }
        Ok(Self(text))
    }

    /// The line, or a window of it around the bytes `span` when the line is too long.
    ///
    /// `line` has no line ending, and `span` is a range of its bytes that starts and ends between
    /// two characters. The work depends on [`LineText::MAX`] and not on the length of the line,
    /// so many occurrences on one long line stay cheap.
    pub fn around(line: &str, span: std::ops::Range<usize>) -> Result<Self, String> {
        if line.get(span.clone()).is_none() {
            return Err(format!(
                "the bytes {} to {} are not a stretch of a line of {} bytes",
                span.start,
                span.end,
                line.len()
            ));
        }
        if Self::fits(line) {
            return Self::new(line.to_owned());
        }
        // Two characters are kept for the two marks. The window takes the span first, then the
        // text before it and after it in equal parts, and gives what one side cannot use to the
        // other side.
        let room = Self::MAX - 2;
        let (mut start, mut end, mut held) = (span.start, span.start, 0);
        for character in line[span].chars().take(room) {
            end += character.len_utf8();
            held += 1;
        }
        let mut before = line[..start].chars().rev();
        let after = line[end..].chars();
        let left: usize = before
            .by_ref()
            .take((room - held) / 2)
            .map(char::len_utf8)
            .inspect(|_| held += 1)
            .sum();
        start -= left;
        end += after
            .take(room - held)
            .map(char::len_utf8)
            .inspect(|_| held += 1)
            .sum::<usize>();
        start -= before.take(room - held).map(char::len_utf8).sum::<usize>();
        let mut text = String::with_capacity(end - start + 2 * Self::CUT.len_utf8());
        if start > 0 {
            text.push(Self::CUT);
        }
        text.push_str(&line[start..end]);
        if end < line.len() {
            text.push(Self::CUT);
        }
        Self::new(text)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Whether a text has at most MAX characters. A text of at most MAX bytes is not counted,
    /// and the count of a longer text stops at the first character past the limit.
    fn fits(text: &str) -> bool {
        text.len() <= Self::MAX || text.chars().nth(Self::MAX).is_none()
    }
}

impl TryFrom<String> for LineText {
    type Error = String;
    fn try_from(text: String) -> Result<Self, Self::Error> {
        Self::new(text)
    }
}

impl From<LineText> for String {
    fn from(text: LineText) -> Self {
        text.0
    }
}

impl fmt::Display for LineText {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str(&self.0)
    }
}
