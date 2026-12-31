use std::collections::HashSet;
use std::ops::{ControlFlow, Range};

use code_contract::{EvidenceSource, Origin, Provider};
use sqlparser::ast::{AlterTableOperation, Ident, ObjectName, Spanned, Statement, TableConstraint, Visit};
use sqlparser::dialect::Dialect;
use sqlparser::keywords::Keyword;
use sqlparser::tokenizer::{Location, Span, Token, TokenWithSpan, Tokenizer, Word};
use tree_sitter::Node;

use super::{Document, Format, Item, Kind, ParseFailure, tree};
use dialect::SqlDialect;
use refs::Tables;

mod blocks;
mod columns;
mod definitions;
pub(crate) mod dialect;
pub(crate) mod mentions;
mod object_names;
mod refs;
mod statements;
#[cfg(test)]
mod tests;
mod unread;

pub(super) fn origin() -> Origin {
    Origin {
        source: EvidenceSource::LanguageProvider,
        program: Provider { name: "sqlparser".to_owned(), version: "0.64.0".to_owned() },
    }
}

/// The dialect a file's own `-- dialect:` line declares, else the one its project declares.
fn dialect(text: &str, project: Option<SqlDialect>) -> Result<Box<dyn Dialect>, ParseFailure> {
    let mut declarations = text
        .lines()
        .map(str::trim_start)
        .take_while(|line| line.is_empty() || line.starts_with("--"))
        .filter_map(|line| line.strip_prefix("-- dialect:").map(str::trim));
    let declared = declarations.next();
    let named = match declared {
        Some(name) if declarations.next().is_none() => SqlDialect::named(name),
        Some(_) => None,
        None => project,
    };
    named.map(SqlDialect::parser).ok_or_else(|| {
        ParseFailure::UnknownSqlDialect(
            declared
                .filter(|value| !value.is_empty())
                .map(str::to_owned),
        )
    })
}

/// Reads a SQL file. A UTF-8 byte order mark is three bytes that no statement starts with: they are
/// blanked in place, so that every place stays the bytes of the file.
pub(super) fn read(format: Format, text: &str, project: Option<SqlDialect>) -> Result<Document, ParseFailure> {
    match text.strip_prefix('\u{feff}') {
        Some(rest) => read_statements(format, &format!("   {rest}"), project),
        None => read_statements(format, text, project),
    }
}

/// The text of a SQL file with each statement that tree-sitter-sequel misreads blanked in place,
/// its line breaks kept, until the rest parses with no error node. A file that declares no dialect is
/// split into statements by sqlparser's generic tokenizer: a wrong split only blanks more, and the
/// tree of what is left is checked again.
pub(super) fn readable(format: Format, text: &str) -> Result<String, ParseFailure> {
    let dialect = dialect(text, None).unwrap_or_else(|_| Box::new(sqlparser::dialect::GenericDialect {}));
    let pieces = statements::pieces(&*dialect, text)?;
    let mut readable = text.to_owned();
    for _ in 0..=pieces.len() {
        let misread = faults(format.tolerant_syntax(&readable)?.root_node());
        if misread.is_empty() {
            return Ok(readable);
        }
        let blanked = blank_misread(text, &readable, &pieces, &misread)?;
        if blanked == readable {
            return Err(ParseFailure::Syntax);
        }
        readable = blanked;
    }
    Err(ParseFailure::Syntax)
}

/// Where a tree's errors are, by bytes: each error node and missing token, and each node that holds
/// an error that none of its visible children holds, as a token that tree-sitter-sequel inserts
/// hidden inside a keyword.
fn faults(root: Node<'_>) -> Vec<Range<usize>> {
    fn collect(node: Node<'_>, found: &mut Vec<Range<usize>>) {
        let erring: Vec<Node<'_>> = node
            .children(&mut node.walk())
            .filter(Node::has_error)
            .collect();
        if node.is_error() || node.is_missing() || erring.is_empty() {
            found.push(node.byte_range());
            return;
        }
        for child in erring {
            collect(child, found);
        }
    }
    let mut found = Vec::new();
    if root.has_error() {
        collect(root, &mut found);
    }
    found
}

/// `readable` with each statement of `text` that a misread range touches blanked.
fn blank_misread(
    text: &str,
    readable: &str,
    pieces: &[Range<usize>],
    misread: &[Range<usize>],
) -> Result<String, ParseFailure> {
    let mut bytes = readable.as_bytes().to_vec();
    let touched = pieces.iter().filter(|piece| {
        misread
            .iter()
            .any(|error| error.start <= piece.end && piece.start <= error.end)
    });
    for piece in touched {
        statements::blank(&mut bytes, text, &with_semicolon(text, piece), &[])?;
    }
    String::from_utf8(bytes).map_err(|_| ParseFailure::Syntax)
}

/// A statement with the semicolon that ends it, when only blank text lies between.
fn with_semicolon(text: &str, piece: &Range<usize>) -> Range<usize> {
    let rest = text.get(piece.end..).unwrap_or_default();
    let blank = rest.len() - rest.trim_start().len();
    let end = if rest.trim_start().starts_with(';') {
        piece.end + blank + 1
    } else {
        piece.end
    };
    piece.start..end
}

fn read_statements(format: Format, text: &str, project: Option<SqlDialect>) -> Result<Document, ParseFailure> {
    let dialect = dialect(text, project)?;
    let statements::Statements { read: statements, text: owned, extents, unread } = statements::read(&*dialect, text)?;
    let text = owned.as_ref();
    let source = Source::new(text);
    let syntax = format
        .syntax(text)
        .or_else(|_| {
            let masked = source.mask_syntax_gaps(&*dialect, &statements)?;
            format.syntax(&masked)
        })
        .or_else(|_| format.tolerant_syntax(text))?;
    let root = syntax.root_node();
    let misread = unread::misread(root);
    let mut unchecked = Vec::new();
    let mut document = Document { unread, ..Document::default() };
    let mut tables = Tables::new(&source);
    let mut columns = columns::Migration::default();
    for (index, statement) in statements.iter().enumerate() {
        let whole = source.misread(&misread, statement, extents.get(index))?;
        document.unread.extend(
            whole
                .iter()
                .filter_map(|whole| unread::unchecked(statement, whole)),
        );
        unchecked.extend(whole.clone());
        document
            .items
            .extend(source.declarations(&*dialect, root, statement, whole.as_ref())?);
        let relation = definitions::relation_declaration(statement)?;
        document.sql_relation_names.extend(relation.iter().cloned());
        columns.read(statement, relation, &source, &mut document.links)?;
        document
            .unread
            .extend(source.unread_index(root, statement)?);
        match statement.visit(&mut tables) {
            ControlFlow::Break(error) => return Err(error),
            ControlFlow::Continue(()) => {}
        }
    }
    let query_tables: HashSet<_> = document
        .links
        .iter()
        .filter(|link| matches!(link.target, super::Destination::QueryTable(_)))
        .map(|link| (link.at.start, link.at.end))
        .collect();
    document.links.extend(
        tables
            .links
            .into_iter()
            .filter(|link| !query_tables.contains(&(link.at.start, link.at.end))),
    );
    document.unread.extend(tables.unread);
    document
        .unread
        .extend(unread::unread(root, &tables.examined, &unchecked));
    Ok(document)
}

struct Source<'a> {
    text: &'a str,
    lines: Vec<usize>,
}

impl<'a> Source<'a> {
    fn new(text: &'a str) -> Self {
        Self {
            text,
            lines: std::iter::once(0)
                .chain(text.match_indices('\n').map(|(at, _)| at + 1))
                .collect(),
        }
    }

    fn offset(&self, at: Location) -> Option<usize> {
        let row = usize::try_from(at.line.checked_sub(1)?).ok()?;
        let column = usize::try_from(at.column.checked_sub(1)?).ok()?;
        let start = *self.lines.get(row)?;
        let end = self.lines.get(row + 1).copied().unwrap_or(self.text.len());
        self.text[start..end]
            .char_indices()
            .map(|(at, _)| start + at)
            .chain(std::iter::once(end))
            .nth(column)
    }

    fn range(&self, span: Span) -> Result<Range<usize>, ParseFailure> {
        let start = self.offset(span.start).ok_or(ParseFailure::Syntax)?;
        let end = self.offset(span.end).ok_or(ParseFailure::Syntax)?;
        (start < end)
            .then_some(start..end)
            .ok_or(ParseFailure::Syntax)
    }

    fn unread_index(&self, root: Node<'_>, statement: &Statement) -> Result<Option<super::Unread>, ParseFailure> {
        let Statement::CreateIndex(index) = statement else {
            return Ok(None);
        };
        if index.name.is_some() {
            return Ok(None);
        }
        let at = self.range(index.table_name.span())?;
        let extent = root
            .named_descendant_for_byte_range(at.start, at.end)
            .and_then(|node| tree::ancestors(node).find(|node| node.kind() == "create_index"))
            .ok_or(ParseFailure::Syntax)?
            .byte_range();
        Ok(Some(super::Unread {
            at: extent,
            reason: "an index without a name is not read".to_owned(),
        }))
    }

    // Tree-sitter misses DROP TRIGGER and the deferred validation modifier on a foreign key.
    // Mask only SQL-parser-validated syntax while preserving the original byte positions.
    fn mask_syntax_gaps(&self, dialect: &dyn Dialect, statements: &[Statement]) -> Result<String, ParseFailure> {
        let names: HashSet<_> = statements
            .iter()
            .filter_map(|statement| match statement {
                Statement::DropTrigger(trigger) => Some(trigger.trigger_name.span().start),
                _ => None,
            })
            .collect();
        let modifier_ends: Vec<_> = statements
            .iter()
            .filter_map(foreign_key_modifier_end)
            .collect();
        if names.is_empty() && modifier_ends.is_empty() {
            return Err(ParseFailure::Syntax);
        }
        let mut tokens = Tokenizer::new(dialect, self.text)
            .tokenize_with_location()
            .map_err(|_| ParseFailure::Syntax)?;
        tokens.retain(|token| !matches!(token.token, Token::Whitespace(_)));
        let drops = tokens
            .split_inclusive(|token| token.token == Token::SemiColon)
            .filter_map(|tokens| drop_trigger_span(tokens, &names));
        let modifiers = modifier_ends
            .into_iter()
            .filter_map(|end| foreign_key_modifier(&tokens, end))
            .flatten();
        let mut masked = self.text.as_bytes().to_vec();
        for span in drops.chain(modifiers) {
            let bytes = masked
                .get_mut(self.range(span)?)
                .ok_or(ParseFailure::Syntax)?;
            for byte in bytes.iter_mut().filter(|byte| **byte != b'\n') {
                *byte = b' ';
            }
        }
        String::from_utf8(masked).map_err(|_| ParseFailure::Syntax)
    }

    /// The range of a statement that the syntax tree misread, whose extent comes from sqlparser.
    fn misread(
        &self,
        misread: &[Range<usize>],
        statement: &Statement,
        extent: Option<&Range<usize>>,
    ) -> Result<Option<Range<usize>>, ParseFailure> {
        if misread.is_empty() {
            return Ok(None);
        }
        let whole = match extent {
            Some(extent) => extent.clone(),
            None => self.range(statement.span())?,
        };
        Ok(misread
            .iter()
            .any(|error| error.start < whole.end && whole.start < error.end)
            .then_some(whole))
    }

    fn item(
        &self,
        root: Node<'_>,
        (name, span): (String, Span),
        node_kind: &str,
        kind: Kind,
        whole: Option<&Range<usize>>,
    ) -> Result<Item, ParseFailure> {
        let at = self.range(span)?;
        let extent = match whole {
            Some(whole) => whole.clone(),
            None => root
                .named_descendant_for_byte_range(at.start, at.end)
                .and_then(|node| tree::ancestors(node).find(|node| node.kind() == node_kind))
                .ok_or(ParseFailure::Syntax)?
                .byte_range(),
        };
        Ok(Item { name, at, extent, kind, members: Vec::new() })
    }

    fn declarations(
        &self,
        dialect: &dyn Dialect,
        root: Node<'_>,
        statement: &Statement,
        whole: Option<&Range<usize>>,
    ) -> Result<Vec<Item>, ParseFailure> {
        let mut items = Vec::new();
        match statement {
            Statement::CreateTable(table) => {
                items.push(self.item(
                    root,
                    (table_name(&parts(&table.name)?), table.name.span()),
                    "create_table",
                    Kind::Table,
                    whole,
                )?);
                for column in &table.columns {
                    let definition = whole
                        .map(|_| statements::element(dialect, self.text, self.range(column.name.span)?.start))
                        .transpose()?;
                    items.push(self.item(
                        root,
                        (identifier(&column.name), column.name.span),
                        "column_definition",
                        Kind::Column,
                        definition.as_ref(),
                    )?);
                }
            }
            Statement::CreateIndex(index) => {
                if let Some(name) = &index.name {
                    items.push(self.item(
                        root,
                        (table_name(&parts(name)?), name.span()),
                        "create_index",
                        Kind::Index,
                        whole,
                    )?);
                }
            }
            _ => {}
        }
        Ok(items)
    }
}

fn foreign_key_modifier_end(statement: &Statement) -> Option<Location> {
    let Statement::AlterTable(alter) = statement else {
        return None;
    };
    let AlterTableOperation::AddConstraint { constraint: TableConstraint::ForeignKey(_), not_valid: true } =
        alter.operations.last()?
    else {
        return None;
    };
    let end = &alter.end_token.0;
    Some(if end.token == Token::SemiColon {
        end.span.start
    } else {
        end.span.end
    })
}

fn foreign_key_modifier(tokens: &[TokenWithSpan], end: Location) -> Option<[Span; 2]> {
    let before = tokens.partition_point(|token| token.span.end <= end);
    let [.., not, valid] = tokens.get(..before)? else {
        return None;
    };
    matches!(
        (&not.token, &valid.token),
        (
            Token::Word(Word { keyword: Keyword::NOT, .. }),
            Token::Word(Word { keyword: Keyword::VALID, .. }),
        )
    )
    .then_some([not.span, valid.span])
}

fn drop_trigger_span(tokens: &[TokenWithSpan], names: &HashSet<Location>) -> Option<Span> {
    let [drop, trigger, rest @ ..] = tokens else {
        return None;
    };
    let keywords = (&drop.token, &trigger.token);
    if matches!(
        keywords,
        (
            Token::Word(Word { keyword: Keyword::DROP, .. }),
            Token::Word(Word { keyword: Keyword::TRIGGER, .. }),
        )
    ) && rest.iter().any(|token| names.contains(&token.span.start))
    {
        Some(drop.span.union(&rest.last()?.span))
    } else {
        None
    }
}

fn parts(name: &ObjectName) -> Result<Vec<String>, ParseFailure> {
    name.0
        .iter()
        .map(|part| part.as_ident().map(identifier).ok_or(ParseFailure::Syntax))
        .collect()
}

pub(crate) fn may_name_relation(place: &[String], declared: &[String]) -> bool {
    place.ends_with(declared) || declared.ends_with(place)
}

pub(crate) fn table_name(parts: &[String]) -> String {
    parts
        .iter()
        .map(|part| {
            if part.contains(['.', '"']) {
                return Ident::with_quote('"', part).to_string();
            }
            part.clone()
        })
        .collect::<Vec<_>>()
        .join(".")
}

fn identifier(ident: &Ident) -> String {
    ident
        .quote_style
        .map_or_else(|| ident.value.to_ascii_lowercase(), |_| ident.value.clone())
}
