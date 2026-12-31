//! The tables that the statements of a SQL file name. The visitor of `sqlparser` reaches most of
//! them; `definitions` and `object_names` read the rest.

use std::collections::HashSet;
use std::ops::{ControlFlow, Range};

use sqlparser::ast::{ObjectName, Query, Spanned, Statement, TableFactor, Visitor};
use sqlparser::tokenizer::Span;

use super::{Source, parts};
use crate::syntax::formats::{Destination, Format, Link, ParseFailure, Unread};

/// Collects the table links, the unread constructs and every name that the reader looked at.
pub(super) struct Tables<'a> {
    source: &'a Source<'a>,
    pub(super) links: Vec<Link>,
    pub(super) unread: Vec<Unread>,
    /// The byte range of each name the reader looked at, whether it names a table or not.
    pub(super) examined: HashSet<(usize, usize)>,
    ctes: Vec<Vec<(String, (u64, u64))>>,
    /// Names that a statement declares, or that a table function calls: they are not references.
    not_references: Vec<Span>,
}

impl<'a> Tables<'a> {
    pub(super) fn new(source: &'a Source<'a>) -> Self {
        Self {
            source,
            links: Vec::new(),
            unread: Vec::new(),
            examined: HashSet::new(),
            ctes: Vec::new(),
            not_references: Vec::new(),
        }
    }

    pub(super) fn examine(&mut self, span: Span) -> Result<Range<usize>, ParseFailure> {
        let at = self.source.range(span)?;
        self.examined.insert((at.start, at.end));
        Ok(at)
    }

    pub(super) fn examine_all<'n>(&mut self, names: impl IntoIterator<Item = &'n ObjectName>) -> Result<(), ParseFailure> {
        names
            .into_iter()
            .try_for_each(|name| self.examine(name.span()).map(|_| ()))
    }

    /// A table that a statement names. The name is a reference, never a declaration.
    pub(super) fn record(&mut self, name: &ObjectName) -> Result<(), ParseFailure> {
        let at = self.examine(name.span())?;
        self.link(at, parts(name)?);
        Ok(())
    }

    pub(super) fn link(&mut self, at: Range<usize>, table: Vec<String>) {
        self.links
            .push(Link { at, target: Destination::Table(table), format: Format::SQL });
    }

    pub(super) fn link_span(&mut self, span: Span, table: Vec<String>) -> Result<(), ParseFailure> {
        let at = self.source.range(span)?;
        self.link(at, table);
        Ok(())
    }

    pub(super) fn note_unread(&mut self, span: Span, reason: &str) -> Result<(), ParseFailure> {
        let at = self.source.range(span)?;
        self.unread.push(Unread { at, reason: reason.to_owned() });
        Ok(())
    }

    /// A name that a statement defines. It is examined, and it is never a reference.
    pub(super) fn declared(&mut self, name: &ObjectName) -> Result<(), ParseFailure> {
        self.examine(name.span())?;
        self.not_references.push(name.span());
        Ok(())
    }

    fn relation(&mut self, name: &ObjectName) -> Result<(), ParseFailure> {
        if self.not_references.contains(&name.span()) {
            return self.examine(name.span()).map(|_| ());
        }
        self.record(name)
    }

    fn table_factor(&mut self, factor: &TableFactor) -> Result<(), ParseFailure> {
        let TableFactor::Table { name, args, .. } = factor else {
            return Ok(());
        };
        if args.is_some() || self.names_a_cte(name)? {
            self.not_references.push(name.span());
        }
        Ok(())
    }

    /// A single-part name that a query's `WITH` clause defines, and that is visible at this place.
    fn names_a_cte(&self, name: &ObjectName) -> Result<bool, ParseFailure> {
        let names = parts(name)?;
        let place = name.span().start;
        Ok(matches!(names.as_slice(), [local]
            if self.ctes.iter().flatten().any(|(alias, visible)| alias == local && *visible <= (place.line, place.column))))
    }

    fn statement(&mut self, statement: &Statement) -> Result<(), ParseFailure> {
        match statement {
            Statement::CreateTable(_)
            | Statement::CreateView(_)
            | Statement::CreateVirtualTable { .. }
            | Statement::CreateForeignTable(_)
            | Statement::CreateIndex(_) => self.definition(statement),
            Statement::CreateTrigger(trigger) => self.trigger(trigger),
            Statement::AlterTable(alter) => self.altered_table(alter),
            Statement::Drop { .. }
            | Statement::DropTrigger(_)
            | Statement::Grant(_)
            | Statement::Revoke(_)
            | Statement::Comment { .. } => self.object_statement(statement),
            _ => Ok(()),
        }
    }
}

impl Visitor for Tables<'_> {
    type Break = ParseFailure;

    fn pre_visit_query(&mut self, query: &Query) -> ControlFlow<Self::Break> {
        let aliases = query.with.as_ref().map_or_else(Vec::new, |with| {
            with.cte_tables
                .iter()
                .map(|cte| {
                    let end = cte.query.span().end;
                    let visible = if with.recursive {
                        (0, 0)
                    } else {
                        (end.line, end.column)
                    };
                    (super::identifier(&cte.alias.name), visible)
                })
                .collect()
        });
        self.ctes.push(aliases);
        ControlFlow::Continue(())
    }

    fn post_visit_query(&mut self, _query: &Query) -> ControlFlow<Self::Break> {
        self.ctes.pop();
        ControlFlow::Continue(())
    }

    fn pre_visit_table_factor(&mut self, factor: &TableFactor) -> ControlFlow<Self::Break> {
        self.table_factor(factor)
            .map_or_else(ControlFlow::Break, ControlFlow::Continue)
    }

    fn pre_visit_relation(&mut self, relation: &ObjectName) -> ControlFlow<Self::Break> {
        self.relation(relation)
            .map_or_else(ControlFlow::Break, ControlFlow::Continue)
    }

    fn pre_visit_statement(&mut self, statement: &Statement) -> ControlFlow<Self::Break> {
        self.statement(statement)
            .map_or_else(ControlFlow::Break, ControlFlow::Continue)
    }
}
