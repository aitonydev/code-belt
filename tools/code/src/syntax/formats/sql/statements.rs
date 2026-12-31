//! The statements of a SQL file that sqlparser reads. A statement it cannot read, such as a
//! PostgreSQL `DO $$ … $$` block, is blanked in place, so the rest of the file is still read at its
//! own byte positions, and the blanked statement is an unread region that names why.

use std::borrow::Cow;
use std::ops::Range;

use sqlparser::ast::Statement;
use sqlparser::dialect::Dialect;
use sqlparser::parser::{Parser, ParserError};
use sqlparser::tokenizer::{Span, Token, Tokenizer};

use super::super::{ParseFailure, Unread};
use super::{Source, blocks};

/// The statements, the text they were read from, the extent of each statement from its first token
/// to the last before its semicolon, and the statements left unread. The extents are empty when the statements do
/// not split at their semicolons, as a MySQL routine body does.
pub(super) struct Statements<'t> {
    pub(super) read: Vec<Statement>,
    pub(super) text: Cow<'t, str>,
    pub(super) extents: Vec<Range<usize>>,
    pub(super) unread: Vec<Unread>,
}

pub(super) fn read<'t>(dialect: &dyn Dialect, text: &'t str) -> Result<Statements<'t>, ParseFailure> {
    let whole = pieces(dialect, text)?;
    if let Ok(read) = parse(dialect, text) {
        return Ok(Statements::aligned(
            read,
            Cow::Borrowed(text),
            whole,
            Vec::new(),
        ));
    }
    let unparsed: Vec<_> = whole
        .into_iter()
        .filter(|at| {
            text.get(at.clone())
                .is_none_or(|words| parse(dialect, words).is_err())
        })
        .collect();
    let mut blanked = text.as_bytes().to_vec();
    let mut unread = Vec::new();
    for at in unparsed {
        let inner = blocks::inner_statements(dialect, text, &at);
        blank(
            &mut blanked,
            text,
            &at,
            inner.as_deref().unwrap_or_default(),
        )?;
        if inner.is_none() {
            unread.push(Unread { at, reason: "sqlparser 0.64.0 does not read this statement".to_owned() });
        }
    }
    let text = String::from_utf8(blanked).map_err(|_| ParseFailure::Syntax)?;
    let read = parse(dialect, &text).map_err(|_| ParseFailure::Syntax)?;
    let extents = pieces(dialect, &text)?;
    Ok(Statements::aligned(read, Cow::Owned(text), extents, unread))
}

/// Blanks a statement in place, leaving the byte ranges `keep` of it as they are, so that every
/// other byte of the file keeps its position.
pub(super) fn blank(blanked: &mut [u8], text: &str, at: &Range<usize>, keep: &[Range<usize>]) -> Result<(), ParseFailure> {
    blanked
        .get_mut(at.clone())
        .ok_or(ParseFailure::Syntax)?
        .iter_mut()
        .filter(|byte| **byte != b'\n')
        .for_each(|byte| *byte = b' ');
    for kept in keep {
        let original = text.as_bytes().get(kept.clone());
        let target = blanked.get_mut(kept.clone());
        let (Some(original), Some(target)) = (original, target) else {
            return Err(ParseFailure::Syntax);
        };
        target.copy_from_slice(original);
    }
    Ok(())
}

impl<'t> Statements<'t> {
    fn aligned(read: Vec<Statement>, text: Cow<'t, str>, mut extents: Vec<Range<usize>>, unread: Vec<Unread>) -> Self {
        if extents.len() != read.len() {
            extents.clear();
        }
        Self { read, text, extents, unread }
    }
}

/// The byte range of each statement, from its first token to the last before its semicolon.
pub(super) fn pieces(dialect: &dyn Dialect, text: &str) -> Result<Vec<Range<usize>>, ParseFailure> {
    let source = Source::new(text);
    let mut tokens = Tokenizer::new(dialect, text)
        .tokenize_with_location()
        .map_err(|_| ParseFailure::Syntax)?;
    tokens.retain(|token| !matches!(token.token, Token::Whitespace(_) | Token::EOF));
    tokens
        .split(|token| token.token == Token::SemiColon)
        .filter_map(|statement| Some((statement.first()?, statement.last()?)))
        .map(|(first, last)| source.range(Span::new(first.span.start, last.span.end)))
        .collect()
}

/// The byte range of the element of a list that starts at `start`, such as a column of a table:
/// up to the last token before the comma or closing bracket that ends it at its own depth.
pub(super) fn element(dialect: &dyn Dialect, text: &str, start: usize) -> Result<Range<usize>, ParseFailure> {
    let rest = text.get(start..).ok_or(ParseFailure::Syntax)?;
    let mut tokens = Tokenizer::new(dialect, rest)
        .tokenize_with_location()
        .map_err(|_| ParseFailure::Syntax)?;
    tokens.retain(|token| !matches!(token.token, Token::Whitespace(_) | Token::EOF));
    let mut depth = 0_usize;
    let within = tokens.iter().take_while(|token| match token.token {
        Token::LParen => {
            depth += 1;
            true
        }
        Token::RParen | Token::Comma if depth == 0 => false,
        Token::RParen => {
            depth -= 1;
            true
        }
        _ => true,
    });
    let last = within.last().ok_or(ParseFailure::Syntax)?;
    let end = Source::new(rest).range(last.span)?.end;
    Ok(start..start + end)
}

pub(super) fn parse(dialect: &dyn Dialect, text: &str) -> Result<Vec<Statement>, ParserError> {
    Parser::new(dialect)
        .with_recursion_limit(48)
        .try_with_sql(text)
        .and_then(|mut parser| parser.parse_statements())
}
