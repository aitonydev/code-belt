//! The SQL that a TypeScript or JavaScript file holds in a template literal: the template of a
//! `sql` tag, or a template that a `/* sql */` comment comes right before. The SQL is read as a
//! SQL file is, and the dialect is the one its own `-- dialect:` line declares.

use std::ops::Range;

use code_contract::LanguageName;
use oxc::ast::ast::{Expression, Program, StringLiteral, TaggedTemplateExpression, TemplateElement, TemplateLiteral};
use oxc::ast_visit::{Visit, walk};
use oxc::{allocator::Allocator, ast::Comment, parser::Parser, span::Span};

use super::byte;
use super::formats::{Format, Item, ParseFailure, SqlDialect, Unread};

/// One template of the file that holds SQL.
#[derive(Debug)]
pub(crate) struct Region {
    /// The template, from its first backtick to its last.
    pub at: Range<usize>,
    pub language: LanguageName,
    pub reading: Reading,
    /// The template declares no dialect, so its project's dialect can still read it.
    awaits_dialect: bool,
}

impl Region {
    pub(crate) const fn awaits_dialect(&self) -> bool {
        self.awaits_dialect
    }

    /// Reads again, in the dialect that the project declares, a template that declared none.
    pub(crate) fn read_in(&mut self, text: &str, project: SqlDialect) {
        if self.awaits_dialect {
            (self.reading, self.awaits_dialect) = read_sql(text, &self.at, Some(project));
        }
    }
}

#[derive(Debug)]
pub(crate) enum Reading {
    /// The SQL was read: its tables, each with its columns as members, and the constructs that it
    /// does not read. Every place is a place of the file.
    Read {
        items: Vec<Item>,
        unread: Vec<Unread>,
    },
    /// The SQL was not read, for the stated reason.
    Unread { reason: String },
}

/// Every template of the program that holds SQL, in the order of position.
pub(crate) fn regions(program: &Program<'_>, text: &str) -> Vec<Region> {
    let mut found = Templates { text, comments: &program.comments, regions: Vec::new() };
    found.visit_program(program);
    found.regions
}

struct Templates<'t> {
    text: &'t str,
    comments: &'t [Comment],
    regions: Vec<Region>,
}

impl<'a> Visit<'a> for Templates<'_> {
    fn visit_tagged_template_expression(&mut self, it: &TaggedTemplateExpression<'a>) {
        if is_sql_tag(&it.tag) {
            self.push(&it.quasi);
        }
        walk::walk_tagged_template_expression(self, it);
    }

    fn visit_template_literal(&mut self, it: &TemplateLiteral<'a>) {
        if self.marked(byte(it.span.start)) {
            self.push(it);
        }
        walk::walk_template_literal(self, it);
    }
}

impl Templates<'_> {
    /// Whether the nearest comment before this template is a `/* sql */` with nothing between.
    fn marked(&self, at: usize) -> bool {
        let before = self
            .comments
            .partition_point(|comment| byte(comment.span.end) <= at);
        let Some(comment) = before
            .checked_sub(1)
            .and_then(|index| self.comments.get(index))
        else {
            return false;
        };
        let words = self
            .text
            .get(byte(comment.content_span().start)..byte(comment.content_span().end));
        let gap = self.text.get(byte(comment.span.end)..at);
        comment.is_block() && words.is_some_and(|words| words.trim() == "sql") && gap.is_some_and(|gap| gap.trim().is_empty())
    }

    fn push(&mut self, template: &TemplateLiteral<'_>) {
        let at = byte(template.span.start)..byte(template.span.end);
        let (reading, awaits_dialect) = if template.expressions.is_empty() {
            read_sql(self.text, &at, None)
        } else {
            (
                Reading::Unread { reason: "embedded sql has an interpolation and is not read".to_owned() },
                false,
            )
        };
        self.regions
            .push(Region { at, language: LanguageName::Sql, reading, awaits_dialect });
    }
}

fn is_sql_tag(tag: &Expression<'_>) -> bool {
    matches!(tag, Expression::Identifier(identifier) if identifier.name == "sql")
}

/// Reads the SQL between the backticks of a template, in its own dialect, else in the project's.
/// The places of the SQL move to the file. The flag says the template declared no dialect and the
/// project gave none.
fn read_sql(text: &str, template: &Range<usize>, project: Option<SqlDialect>) -> (Reading, bool) {
    let body = template.start + 1..template.end - 1;
    let Some(sql) = text.get(body.clone()) else {
        return (
            unread("embedded sql is not read: its bytes are not text".to_owned()),
            false,
        );
    };
    match Format::from_language(LanguageName::Sql).map(|format| format.parse_in(sql, project)) {
        Some(Ok(document)) => (
            Reading::Read {
                items: document
                    .items
                    .into_iter()
                    .map(|item| shifted_item(item, body.start))
                    .collect(),
                unread: document
                    .unread
                    .into_iter()
                    .map(|mut unread| {
                        shift(&mut unread.at, body.start);
                        unread
                    })
                    .collect(),
            },
            false,
        ),
        Some(Err(failure)) => {
            let undeclared = failure == ParseFailure::UnknownSqlDialect(None);
            (unread(failure_reason(failure)), undeclared)
        }
        None => (
            unread("embedded sql is not read: no SQL reader".to_owned()),
            false,
        ),
    }
}

fn failure_reason(failure: ParseFailure) -> String {
    match failure {
        ParseFailure::UnknownSqlDialect(None) => "embedded sql not parsed: unknown dialect".to_owned(),
        ParseFailure::UnknownSqlDialect(Some(name)) => {
            format!("embedded sql not parsed: unknown dialect {name}")
        }
        ParseFailure::Syntax => "embedded sql not parsed: the SQL does not parse".to_owned(),
    }
}

const fn unread(reason: String) -> Reading {
    Reading::Unread { reason }
}

fn shifted_item(mut item: Item, offset: usize) -> Item {
    shift(&mut item.at, offset);
    shift(&mut item.extent, offset);
    item.members = item
        .members
        .into_iter()
        .map(|member| shifted_item(member, offset))
        .collect();
    item
}

const fn shift(bytes: &mut Range<usize>, offset: usize) {
    bytes.start += offset;
    bytes.end += offset;
}

/// The string literals and template parts of a script that may name the table `name`, in the order
/// of position. `None`: the file is not a script that the script parser reads. No tool matches
/// application SQL to the migration that declares the table, so this is the hand-built part that
/// `architecture.json` records.
pub(crate) fn naming(file: &str, text: &str, name: &str) -> Option<Vec<Range<usize>>> {
    let allocator = Allocator::default();
    let parsed = Parser::new(&allocator, text, super::script_type(file)?).parse();
    if parsed.fatal_error {
        return None;
    }
    let mut literals = Literals { name, found: Vec::new() };
    literals.visit_program(&parsed.program);
    Some(literals.found)
}

struct Literals<'n> {
    name: &'n str,
    found: Vec<Range<usize>>,
}

impl Literals<'_> {
    fn check(&mut self, content: &str, span: Span) {
        if literals::names_table(content, self.name) {
            self.found.push(byte(span.start)..byte(span.end));
        }
    }
}

impl<'a> Visit<'a> for Literals<'_> {
    fn visit_string_literal(&mut self, it: &StringLiteral<'a>) {
        if let Some(content) = it.value.as_str() {
            self.check(content, it.span);
        }
    }

    fn visit_template_element(&mut self, it: &TemplateElement<'a>) {
        self.check(it.value.raw.as_str(), it.span);
    }
}

pub(crate) mod literals;
#[cfg(test)]
mod tests;
