//! The places of a SQL file that hold the name of a table or a column and that no reader matched to a
//! declaration or a reference. A statement that sqlparser reads but this reader does not record
//! (`VACUUM`, `INHERITS`, `OWNED BY`, `ATTACH PARTITION`) and the body of a function name a table
//! with no link, so an answer about deleting the table must not read them as silence.

use std::ops::Range;

use sqlparser::tokenizer::{Token, TokenWithSpan, Tokenizer};

use super::{Source, dialect::SqlDialect};
use crate::syntax::formats::{Document, Item, ParseFailure};

/// The table whose name is wanted, and one of its columns when the answer is about a column.
pub(crate) struct Wanted<'n> {
    pub(crate) table: &'n str,
    pub(crate) column: Option<&'n str>,
}

/// The byte range of each place of `text` that holds the wanted name and that `document` does not
/// cover with a declaration or a link.
pub(crate) fn unmatched(
    text: &str,
    project: Option<SqlDialect>,
    document: &Document,
    wanted: &Wanted<'_>,
) -> Result<Vec<Range<usize>>, ParseFailure> {
    let dialect = super::dialect(text, project)?;
    let mut tokens = Tokenizer::new(&*dialect, text)
        .tokenize_with_location()
        .map_err(|_| ParseFailure::Syntax)?;
    tokens.retain(|token| !matches!(token.token, Token::Whitespace(_) | Token::EOF));
    let scan = Scan { source: Source::new(text), covered: covered(document), wanted };
    let mut found = Vec::new();
    for statement in tokens.split(|token| token.token == Token::SemiColon) {
        found.extend(scan.statement(statement)?);
    }
    Ok(found)
}

/// The places that a declaration or a link of the document names.
fn covered(document: &Document) -> Vec<Range<usize>> {
    fn items(found: &mut Vec<Range<usize>>, list: &[Item]) {
        for item in list {
            found.push(item.at.clone());
            items(found, &item.members);
        }
    }
    let mut found: Vec<_> = document.links.iter().map(|link| link.at.clone()).collect();
    items(&mut found, &document.items);
    found
}

struct Scan<'a> {
    source: Source<'a>,
    covered: Vec<Range<usize>>,
    wanted: &'a Wanted<'a>,
}

/// What the whole of a statement says about the table.
struct Statement {
    /// It defines a routine, whose quoted body may hold SQL.
    routine: bool,
    /// A word of it names the table.
    mentions: bool,
    /// A link or a declaration covers a word of it that names the table.
    reads: bool,
}

impl Scan<'_> {
    fn statement(&self, tokens: &[TokenWithSpan]) -> Result<Vec<Range<usize>>, ParseFailure> {
        let table = self.wanted.table;
        let mut reads = false;
        for token in tokens.iter().filter(|token| is_word(token, table)) {
            reads |= self.covers(&self.source.range(token.span)?);
        }
        let statement = Statement {
            routine: tokens.iter().any(|token| {
                ["function", "procedure", "rule"]
                    .iter()
                    .any(|word| is_word(token, word))
            }),
            mentions: tokens.iter().any(|token| is_word(token, table)),
            reads,
        };
        let mut found = Vec::new();
        let following = tokens.iter().skip(1).map(Some).chain(std::iter::once(None));
        for (token, next) in tokens.iter().zip(following) {
            found.extend(self.strings(token, statement.routine)?);
            found.extend(self.word(&statement, token, next)?);
        }
        Ok(found)
    }

    /// A word that names the table, or a column of it in a statement about the table, that no link
    /// or declaration covers.
    fn word(
        &self,
        statement: &Statement,
        token: &TokenWithSpan,
        next: Option<&TokenWithSpan>,
    ) -> Result<Option<Range<usize>>, ParseFailure> {
        if !self.names(statement, token) {
            return Ok(None);
        }
        let at = self.source.range(token.span)?;
        Ok((!self.covers(&at) && !self.qualifies(statement, next)).then_some(at))
    }

    fn names(&self, statement: &Statement, token: &TokenWithSpan) -> bool {
        match self.wanted.column {
            Some(column) => statement.mentions && is_word(token, column),
            None => is_word(token, self.wanted.table),
        }
    }

    /// A table that the statement also reads may stand before a period as the qualifier of a
    /// column: `people.id`.
    fn qualifies(&self, statement: &Statement, next: Option<&TokenWithSpan>) -> bool {
        self.wanted.column.is_none() && statement.reads && next.is_some_and(|next| next.token == Token::Period)
    }

    /// The whole-word places of the table name, or of the column, inside a dollar-quoted string, or
    /// a quoted string of a statement that defines a routine, that no link covers. A trigger
    /// function names a column of its table alone: `NEW.updated_at`.
    fn strings(&self, token: &TokenWithSpan, routine: bool) -> Result<Vec<Range<usize>>, ParseFailure> {
        let quoted = match token.token {
            Token::DollarQuotedString(_) => true,
            Token::SingleQuotedString(_) | Token::EscapedStringLiteral(_) => routine,
            _ => false,
        };
        if !quoted {
            return Ok(Vec::new());
        }
        let at = self.source.range(token.span)?;
        let words = self
            .source
            .text
            .get(at.clone())
            .ok_or(ParseFailure::Syntax)?
            .to_ascii_lowercase();
        let mut found = Vec::new();
        for name in std::iter::once(self.wanted.table).chain(self.wanted.column) {
            let name = name.to_ascii_lowercase();
            found.extend(
                words
                    .match_indices(&name)
                    .filter(|(start, found)| whole_word(&words, *start, found.len()))
                    .map(|(start, found)| at.start + start..at.start + start + found.len())
                    .filter(|place| !self.covers(place)),
            );
        }
        Ok(found)
    }

    fn covers(&self, place: &Range<usize>) -> bool {
        self.covered
            .iter()
            .any(|covered| covered.start <= place.start && place.end <= covered.end)
    }
}

fn whole_word(text: &str, start: usize, len: usize) -> bool {
    let word = |byte: Option<&u8>| byte.is_some_and(|byte| byte.is_ascii_alphanumeric() || *byte == b'_');
    let bytes = text.as_bytes();
    !word(start.checked_sub(1).and_then(|before| bytes.get(before))) && !word(bytes.get(start + len))
}

fn is_word(token: &TokenWithSpan, name: &str) -> bool {
    matches!(&token.token, Token::Word(word) if word.value.eq_ignore_ascii_case(name))
}
