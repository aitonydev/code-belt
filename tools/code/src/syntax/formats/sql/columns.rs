//! Column bindings in SELECT expressions, read against preceding statements in the same migration.

use std::collections::{BTreeMap, BTreeSet, btree_map::Entry};
use std::ops::ControlFlow;

use sqlparser::ast::{
    AlterTable, AlterTableOperation, CreateTable, Expr, Ident, ObjectType, Query, SelectItem, SetExpr, Spanned, Statement,
    TableFactor, Visit, Visitor,
};

use super::{Source, identifier, may_name_relation, parts, table_name};
use crate::syntax::formats::{Destination, Format, Link, ParseFailure};

type Columns = BTreeMap<String, String>;

#[derive(Default)]
pub(super) struct Migration {
    tables: BTreeMap<Vec<String>, Option<Columns>>,
    relation_spellings: BTreeSet<Vec<String>>,
}

impl Migration {
    pub(super) fn read(
        &mut self,
        statement: &Statement,
        declared_relation: Option<Vec<String>>,
        source: &Source<'_>,
        links: &mut Vec<Link>,
    ) -> Result<(), ParseFailure> {
        match statement {
            Statement::CreateTable(table) => self.create(table)?,
            Statement::AlterTable(alter) => self.alter(alter)?,
            Statement::Drop { object_type: ObjectType::Table, names, .. } => {
                for name in names {
                    let name = parts(name)?;
                    self.tables.remove(&name);
                    self.relation_spellings.insert(name);
                }
            }
            Statement::Rollback { .. } => self.tables.clear(),
            Statement::Query(query) => read_query(query, self, source, links)?,
            _ => {}
        }
        self.relation_spellings.extend(declared_relation);
        Ok(())
    }

    fn create(&mut self, table: &CreateTable) -> Result<(), ParseFailure> {
        let columns = table.columns.iter().map(|column| {
            let name = identifier(&column.name);
            (name.clone(), name)
        });
        match self.tables.entry(parts(&table.name)?) {
            Entry::Vacant(entry) => {
                let explicit =
                    table.query.is_none() && table.like.is_none() && table.inherits.is_none() && table.partition_of.is_none();
                entry.insert(explicit.then(|| columns.collect()));
            }
            Entry::Occupied(mut entry) => *entry.get_mut() = None,
        }
        Ok(())
    }

    fn alter(&mut self, alter: &AlterTable) -> Result<(), ParseFailure> {
        let name = parts(&alter.name)?;
        self.relation_spellings.insert(name.clone());
        if let Some(columns) = self.tables.get_mut(&name) {
            for operation in &alter.operations {
                alter_columns(columns, operation);
            }
        }
        Ok(())
    }

    fn column(&self, table: &[String], name: &str) -> Destination {
        let Some(Some(columns)) = self.tables.get(table) else {
            return Destination::UnresolvedColumn(
                "the qualified SQL table has no unique preceding definition in this migration",
            );
        };
        match columns.get(name) {
            Some(declared) => Destination::Column { table: table_name(table), name: declared.clone() },
            None if self.has_other_spelling(table) => {
                Destination::UnresolvedColumn("the SQL table has another possible spelling in this migration")
            }
            None => Destination::MissingColumn { table: table_name(table), name: name.to_owned() },
        }
    }

    fn has_other_spelling(&self, table: &[String]) -> bool {
        self.relation_spellings
            .iter()
            .any(|name| name.as_slice() != table && may_name_relation(table, name))
    }
}

fn alter_columns(columns: &mut Option<Columns>, operation: &AlterTableOperation) {
    let Some(known) = columns else { return };
    match operation {
        AlterTableOperation::RenameColumn { old_column_name, new_column_name } => {
            if let Some(declared) = known.remove(&identifier(old_column_name)) {
                known.insert(identifier(new_column_name), declared);
            }
        }
        AlterTableOperation::DropColumn { column_names, .. } => {
            for name in column_names {
                known.remove(&identifier(name));
            }
        }
        AlterTableOperation::AddColumn { .. }
        | AlterTableOperation::RenameTable { .. }
        | AlterTableOperation::Inherit { .. }
        | AlterTableOperation::NoInherit { .. } => {
            *columns = None;
        }
        _ => {}
    }
}

struct Binding {
    qualifiers: Vec<Vec<String>>,
    table: Vec<String>,
    at: sqlparser::tokenizer::Span,
}

impl Binding {
    fn from_factor(factor: &TableFactor) -> Option<Self> {
        let TableFactor::Table {
            name,
            alias,
            args: None,
            with_hints,
            version: None,
            with_ordinality: false,
            partitions,
            json_path: None,
            sample: None,
            index_directives,
            inheritance: None,
        } = factor
        else {
            return None;
        };
        if ![
            with_hints.is_empty(),
            partitions.is_empty(),
            index_directives.is_empty(),
        ]
        .into_iter()
        .all(std::convert::identity)
        {
            return None;
        }
        let parts = parts(name).ok()?;
        let qualifiers = if let Some(alias) = alias {
            if !alias.columns.is_empty() {
                return None;
            }
            vec![vec![identifier(&alias.name)]]
        } else {
            vec![vec![parts.last()?.clone()], parts.clone()]
        };
        Some(Self { qualifiers, table: parts, at: name.span() })
    }
}

fn bindings(query: &Query) -> Option<Vec<Binding>> {
    if query.with.is_some() {
        return None;
    }
    let SetExpr::Select(select) = query.body.as_ref() else {
        return None;
    };
    select
        .from
        .iter()
        .flat_map(|from| std::iter::once(&from.relation).chain(from.joins.iter().map(|join| &join.relation)))
        .map(Binding::from_factor)
        .collect()
}

fn read_query(query: &Query, migration: &Migration, source: &Source<'_>, links: &mut Vec<Link>) -> Result<(), ParseFailure> {
    let bindings = bindings(query);
    if let Some(bindings) = &bindings {
        for binding in bindings {
            links.push(Link {
                at: source.range(binding.at)?,
                target: Destination::QueryTable(binding.table.clone()),
                format: Format::SQL,
            });
        }
    }
    let mut reader = Expressions { migration, source, links, bindings, depth: 0 };
    match query.visit(&mut reader) {
        ControlFlow::Continue(()) => Ok(()),
        ControlFlow::Break(error) => Err(error),
    }
}

struct Expressions<'a, 'source> {
    migration: &'a Migration,
    source: &'a Source<'source>,
    links: &'a mut Vec<Link>,
    bindings: Option<Vec<Binding>>,
    depth: u32,
}

impl Expressions<'_, '_> {
    fn qualified(&self, names: &[Ident]) -> Destination {
        let Some((column, prefix)) = names.split_last() else {
            return Destination::UnresolvedColumn("the SQL column has no identifier");
        };
        let qualifier = prefix.iter().map(identifier).collect::<Vec<_>>();
        let Some(bindings) = self.bindings.as_ref().filter(|_| self.depth == 1) else {
            return Destination::UnresolvedColumn("the SQL column scope is not qualified");
        };
        let mut candidates = bindings
            .iter()
            .filter(|binding| binding.qualifiers.contains(&qualifier));
        match (candidates.next(), candidates.next()) {
            (Some(binding), None) => self.migration.column(&binding.table, &identifier(column)),
            (None, _) => Destination::UnresolvedColumn("the SQL column qualifier does not name a visible table"),
            _ => Destination::UnresolvedColumn("the SQL column qualifier names multiple visible tables"),
        }
    }

    fn wildcard_projections(&mut self, body: &SetExpr) -> Result<(), ParseFailure> {
        match body {
            SetExpr::Select(select) => {
                for item in &select.projection {
                    if matches!(
                        item,
                        SelectItem::Wildcard(_) | SelectItem::QualifiedWildcard(..)
                    ) {
                        self.links.push(Link {
                            at: self.source.range(item.span())?,
                            target: Destination::UnresolvedColumn(
                                "the SQL projection wildcard does not name individual columns",
                            ),
                            format: Format::SQL,
                        });
                    }
                }
            }
            SetExpr::SetOperation { left, right, .. } => {
                self.wildcard_projections(left)?;
                self.wildcard_projections(right)?;
            }
            _ => {}
        }
        Ok(())
    }

    fn expression(&mut self, expression: &Expr) -> Result<(), ParseFailure> {
        let target = match expression {
            Expr::Identifier(_) => Destination::UnresolvedColumn("the SQL column is unqualified"),
            Expr::CompoundIdentifier(names) => self.qualified(names),
            _ => return Ok(()),
        };
        self.links
            .push(Link { at: self.source.range(expression.span())?, target, format: Format::SQL });
        Ok(())
    }
}

impl Visitor for Expressions<'_, '_> {
    type Break = ParseFailure;

    fn pre_visit_query(&mut self, query: &Query) -> ControlFlow<Self::Break> {
        self.depth += 1;
        self.wildcard_projections(&query.body)
            .map_or_else(ControlFlow::Break, ControlFlow::Continue)
    }

    fn post_visit_query(&mut self, _: &Query) -> ControlFlow<Self::Break> {
        self.depth -= 1;
        ControlFlow::Continue(())
    }

    fn pre_visit_expr(&mut self, expression: &Expr) -> ControlFlow<Self::Break> {
        self.expression(expression)
            .map_or_else(ControlFlow::Break, ControlFlow::Continue)
    }
}
