//! The statements inside a PostgreSQL `DO $$ BEGIN statement; … EXCEPTION WHEN name THEN NULL; END $$`
//! block, the form that Drizzle writes around each foreign key. sqlparser does not read the block,
//! but it reads each statement between `BEGIN` and `EXCEPTION`, so those are read at their own
//! bytes. A block with anything else in it (a declaration, a branch, a handler that does work, a
//! statement that does not parse) yields nothing, and the caller leaves the whole block unread.

use std::ops::Range;

use sqlparser::dialect::Dialect;
use sqlparser::tokenizer::{Span, Token, TokenWithSpan, Tokenizer};

use super::Source;
use super::statements::parse;

/// The byte range of each statement of the block that `piece` of `text` holds, each with its own
/// semicolon, or `None` when the piece is not a block that is read whole.
pub(super) fn inner_statements(dialect: &dyn Dialect, text: &str, piece: &Range<usize>) -> Option<Vec<Range<usize>>> {
    let words = text.get(piece.clone())?;
    let body = body(dialect, words)?;
    let source = Source::new(words.get(body.clone())?);
    let tokens = tokens(dialect, source.text)?;
    let segments: Vec<&[TokenWithSpan]> = tokens
        .split_inclusive(|token| token.token == Token::SemiColon)
        .collect();
    let offset = piece.start + body.start;
    let statements = inner(&segments)?
        .iter()
        .map(|segment| statement_range(&source, segment))
        .map(|at| at.map(|at| offset + at.start..offset + at.end))
        .collect::<Option<Vec<_>>>()?;
    all_parse(dialect, text, &statements).then_some(statements)
}

/// The text between the dollar quotes of the one `DO` string, relative to the piece.
fn body(dialect: &dyn Dialect, words: &str) -> Option<Range<usize>> {
    let tokens = tokens(dialect, words)?;
    let [first, rest @ ..] = tokens.as_slice() else {
        return None;
    };
    if !is_word(first, "do") {
        return None;
    }
    let quoted = rest
        .iter()
        .find(|token| matches!(token.token, Token::DollarQuotedString(_)))?;
    let Token::DollarQuotedString(string) = &quoted.token else {
        return None;
    };
    let start = Source::new(words).range(quoted.span).ok()?.start;
    let opening = 2 + string.tag.as_ref().map_or(0, String::len);
    let body = start + opening..start + opening + string.value.len();
    (words.get(body.clone())? == string.value).then_some(body)
}

/// The tokens of the text without whitespace.
fn tokens(dialect: &dyn Dialect, text: &str) -> Option<Vec<TokenWithSpan>> {
    let mut tokens = Tokenizer::new(dialect, text)
        .tokenize_with_location()
        .ok()?;
    tokens.retain(|token| !matches!(token.token, Token::Whitespace(_) | Token::EOF));
    Some(tokens)
}

/// The statements between `BEGIN` and the first `EXCEPTION` or `END`, each with its semicolon, when
/// the rest of the block only closes it: handlers that do nothing, then `END`.
fn inner<'t>(segments: &[&'t [TokenWithSpan]]) -> Option<Vec<&'t [TokenWithSpan]>> {
    let (first, later) = segments.split_first()?;
    let [begin, head @ ..] = *first else {
        return None;
    };
    if !is_word(begin, "begin") {
        return None;
    }
    let all = std::iter::once(head)
        .chain(later.iter().copied())
        .collect::<Vec<_>>();
    let closing = all.iter().position(|segment| {
        segment
            .first()
            .is_some_and(|token| is_word(token, "exception") || is_word(token, "end"))
    })?;
    let (statements, tail) = all.split_at(closing);
    handlers_do_nothing(tail).then(|| statements.to_vec())
}

/// Whether the tail of a block is only handlers that end in `THEN NULL;`, and then `END`.
fn handlers_do_nothing(tail: &[&[TokenWithSpan]]) -> bool {
    let Some((end, handlers)) = tail.split_last() else {
        return false;
    };
    let ends = matches!(end, [token] | [token, _] if is_word(token, "end"));
    ends && handlers.iter().all(|handler| {
        matches!(handler, [.., then, null, semicolon]
            if is_word(then, "then") && is_word(null, "null") && semicolon.token == Token::SemiColon)
    })
}

/// A statement, from its first token to its semicolon. A statement with no semicolon is not one.
fn statement_range(source: &Source<'_>, segment: &[TokenWithSpan]) -> Option<Range<usize>> {
    let [first, .., semicolon] = segment else {
        return None;
    };
    (semicolon.token == Token::SemiColon).then(|| {
        source
            .range(Span::new(first.span.start, semicolon.span.end))
            .ok()
    })?
}

fn all_parse(dialect: &dyn Dialect, text: &str, statements: &[Range<usize>]) -> bool {
    !statements.is_empty()
        && statements.iter().all(|at| {
            text.get(at.clone())
                .is_some_and(|words| parse(dialect, words).is_ok())
        })
}

fn is_word(token: &TokenWithSpan, word: &str) -> bool {
    matches!(&token.token, Token::Word(found) if found.quote_style.is_none() && found.value.eq_ignore_ascii_case(word))
}
