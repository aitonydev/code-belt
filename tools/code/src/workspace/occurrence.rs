//! One occurrence of a name in a file: its bytes, its places as each reader counts them, and the
//! text of its line.

use std::{num::NonZeroU32, path::Path};

use code_contract::{LanguageName, LineText, Position, Span, WorkspacePath};

use super::line::printed_line;
use crate::syntax;

/// One occurrence of a name in a file.
#[derive(Clone, Debug)]
pub(crate) struct Occurrence {
    pub start_byte: usize,
    pub end_byte: usize,
    /// Where it starts as the contract counts: lines and characters, from 1.
    pub position: Position,
    /// The column of the first place after it.
    pub end_column: NonZeroU32,
    /// Where it starts on its line as a language server counts: UTF-16 units, from 0.
    pub utf16_column: u32,
    pub line_text: LineText,
    /// Whether the syntax tree holds an identifier here. An occurrence in a comment or in a
    /// text is not code.
    pub is_code: bool,
    /// Whether the syntax tree says that the file declares a symbol here.
    pub declares: bool,
}

impl Occurrence {
    /// Where it starts as a language server counts: the line and the UTF-16 unit, from 0.
    pub(crate) const fn place(&self) -> (u32, u32) {
        (self.position.line.get() - 1, self.utf16_column)
    }

    /// Whether the name is longer than one character, so that a place lies inside it.
    pub(crate) const fn has_inside(&self) -> bool {
        self.end_column.get() - self.position.column.get() > 1
    }

    /// The place one unit inside the name, or its start when it has no inside. jdtls reads the
    /// start of `getName` in `Owner::getName` as the `::` before it, and answers with the
    /// interface method that the reference fills.
    pub(crate) fn inside(&self) -> (u32, u32) {
        let (line, character) = self.place();
        (line, character + u32::from(self.has_inside()))
    }

    /// The Rust syntax index keys an identifier by its bare name. The native
    /// server reports the token including its raw prefix in every coordinate.
    pub(crate) fn rust_tokens(places: &mut [Self], text: &str) -> Result<(), String> {
        let outside = || "a raw identifier starts outside its line".to_owned();
        for at in places.iter_mut().filter(|at| at.is_code) {
            let Some(start) = at.start_byte.checked_sub(2) else {
                continue;
            };
            if text.get(start..at.start_byte) == Some("r#") {
                // ASCII prefix: two bytes, two scalars and two UTF-16 units.
                // Keep the end, spelling evidence and declaration classification.
                at.start_byte = start;
                at.utf16_column = at.utf16_column.checked_sub(2).ok_or_else(outside)?;
                at.position.column = at
                    .position
                    .column
                    .get()
                    .checked_sub(2)
                    .and_then(NonZeroU32::new)
                    .ok_or_else(outside)?;
            }
        }
        Ok(())
    }

    pub(crate) fn span(&self, file: &WorkspacePath) -> Result<Span, String> {
        let end = Position { line: self.position.line, column: self.end_column };
        Span::new(file.clone(), self.position, end)
    }
}

/// The occurrence at a stretch of bytes that the syntax tree named, as code.
pub(crate) fn occurrence_at(text: &str, start: usize, end: usize) -> Result<Occurrence, String> {
    let outside = || format!("the bytes {start} to {end} are not a stretch of one line");
    let before = text.get(..start).ok_or_else(outside)?;
    let line_start = before.rfind('\n').map_or(0, |newline| newline + 1);
    let line_end = text[start..]
        .find('\n')
        .map_or(text.len(), |newline| start + newline);
    let line = text[line_start..line_end].trim_end_matches('\r');
    let on_line = &before[line_start..];
    let spelled = text.get(start..end).ok_or_else(outside)?;
    let place = |number: usize| {
        u32::try_from(number)
            .ok()
            .and_then(NonZeroU32::new)
            .ok_or_else(outside)
    };
    let characters = on_line.chars().count();
    let line_number = before.bytes().filter(|byte| *byte == b'\n').count() + 1;
    Ok(Occurrence {
        start_byte: start,
        end_byte: end,
        position: Position { line: place(line_number)?, column: place(characters + 1)? },
        end_column: place(characters + 1 + spelled.chars().count())?,
        utf16_column: u32::try_from(on_line.encode_utf16().count()).map_err(|_| outside())?,
        line_text: printed_line(line, start - line_start..end - line_start)?,
        is_code: true,
        declares: false,
    })
}

/// The identifier of code that holds a place. `Ok(None)`: the place holds no identifier, or holds
/// one in a comment or a string. `Err`: the text does not parse, so code and text cannot be told
/// apart.
pub(crate) fn code_identifier_at(text: &str, file: &WorkspacePath, at: Position) -> Result<Option<Occurrence>, String> {
    if syntax::language::of(Path::new(file.as_str())) == Some(LanguageName::Python) {
        return Ok(python_identifier_at(text, at)?.map(|(occurrence, _)| occurrence));
    }
    let Some(bytes) = identifier_bytes(text, at) else {
        return Ok(None);
    };
    let bytes = ruby_method_name(text, file, bytes);
    if let Some(format) = syntax::formats::Format::of(Path::new(file.as_str())).filter(|format| {
        matches!(
            format.language_name(),
            LanguageName::Json | LanguageName::Yaml
        )
    }) {
        let document = format
            .parse(text)
            .map_err(|_| format!("{file} could not be parsed"))?;
        let spelled = text
            .get(bytes.clone())
            .ok_or("the identifier is not a stretch of text")?;
        let is_key = document
            .declarations()
            .iter()
            .any(|(_, key)| key.at.start <= bytes.start && bytes.end <= key.at.end && key.name == spelled);
        return is_key
            .then(|| occurrence_at(text, bytes.start, bytes.end))
            .transpose();
    }
    let spelled = text
        .get(bytes.clone())
        .ok_or("the identifier is not a stretch of text")?;
    let projected;
    let source = if syntax::svelte_script::is_svelte(file) {
        projected = syntax::svelte_script::projection(text)?;
        &projected
    } else {
        text
    };
    let names = syntax::name_in_file(source, file, spelled).ok_or_else(|| format!("{file} could not be parsed"))?;
    if !names.code.contains(&bytes.start) {
        return Ok(None);
    }
    occurrence_at(text, bytes.start, bytes.end).map(Some)
}

/// A Ruby method name may end in `?` or `!`, which is part of the name: `public_address?`. A `!`
/// that begins `!=` is the operator. A name of another language is the word itself.
fn ruby_method_name(text: &str, file: &WorkspacePath, bytes: std::ops::Range<usize>) -> std::ops::Range<usize> {
    let ruby = syntax::language::of(Path::new(file.as_str())) == Some(LanguageName::Ruby);
    let after = text.get(bytes.end..).unwrap_or_default();
    if ruby && (after.starts_with('?') || (after.starts_with('!') && !after.starts_with("!="))) {
        bytes.start..bytes.end + 1
    } else {
        bytes
    }
}

pub(crate) fn python_identifier_at(text: &str, at: Position) -> Result<Option<(Occurrence, bool)>, String> {
    let Some((line_start, line)) = line_of(text, at.line.get()) else {
        return Ok(None);
    };
    let index = usize::try_from(at.column.get() - 1).map_err(|error| error.to_string())?;
    let Some((offset, _)) = line.char_indices().nth(index) else {
        return Ok(None);
    };
    syntax::python::identifier_at(text, line_start + offset)?
        .map(|identifier| {
            occurrence_at(text, identifier.bytes.start, identifier.bytes.end)
                .map(|occurrence| (occurrence, identifier.in_import))
        })
        .transpose()
}

/// The bytes of the identifier that holds a place: the word around its character, when that word
/// starts with a letter or an underscore. A place counts its line and column from 1, the column in
/// characters. An opening quote selects the following word; callers still require syntax
/// evidence before treating it as code.
pub(crate) fn identifier_bytes(text: &str, at: Position) -> Option<std::ops::Range<usize>> {
    let (line_start, line) = line_of(text, at.line.get())?;
    let index = usize::try_from(at.column.get() - 1).ok()?;
    let quoted = matches!(line.chars().nth(index), Some('\'' | '"' | '`'));
    let (inside, character) = line.char_indices().nth(index + usize::from(quoted))?;
    if !continues_identifier(character) {
        return None;
    }
    let start = line[..inside]
        .char_indices()
        .rev()
        .take_while(|(_, character)| continues_identifier(*character))
        .last()
        .map_or(inside, |(start, _)| start);
    let end = line[inside..]
        .char_indices()
        .find(|(_, character)| !continues_identifier(*character))
        .map_or(line.len(), |(after, _)| inside + after);
    let first = line[start..].chars().next()?;
    (!first.is_ascii_digit()).then_some(line_start + start..line_start + end)
}

/// The byte where a line starts, and its text without its ending. Lines count from 1.
fn line_of(text: &str, number: u32) -> Option<(usize, &str)> {
    let wanted = usize::try_from(number).ok()?;
    let mut start = 0;
    for (index, line) in text.split('\n').enumerate() {
        if index + 1 == wanted {
            return Some((start, line.trim_end_matches('\r')));
        }
        start += line.len() + 1;
    }
    None
}

fn continues_identifier(character: char) -> bool {
    character == '_' || character == '$' || character.is_alphanumeric()
}

#[cfg(test)]
#[path = "occurrence_tests.rs"]
mod tests;
