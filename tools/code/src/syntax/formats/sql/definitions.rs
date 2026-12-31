//! The names that a statement declares or changes. The name a statement defines is a declaration,
//! not a reference; the tables that its foreign keys and its trigger refer to are references.

use sqlparser::ast::{
    AlterTable, AlterTableOperation, ColumnOption, ColumnOptionDef, CreateTable, CreateTrigger, Expr, ForeignKeyConstraint,
    Query, SetExpr, Spanned, Statement, TableConstraint,
};

use super::{identifier, parts, refs::Tables};
use crate::syntax::formats::ParseFailure;

impl Tables<'_> {
    pub(super) fn definition(&mut self, statement: &Statement) -> Result<(), ParseFailure> {
        match statement {
            Statement::CreateTable(table) => self.table_definition(table),
            Statement::CreateView(view) => self.declared(&view.name),
            Statement::CreateVirtualTable { name, .. } => self.declared(name),
            Statement::CreateForeignTable(table) => self.declared(&table.name),
            Statement::CreateIndex(index) => index
                .name
                .as_ref()
                .map_or(Ok(()), |name| self.examine(name.span()).map(|_| ())),
            _ => Ok(()),
        }
    }

    fn table_definition(&mut self, table: &CreateTable) -> Result<(), ParseFailure> {
        self.declared(&table.name)?;
        for constraint in &table.constraints {
            if let TableConstraint::ForeignKey(foreign) = constraint {
                self.foreign_key(foreign)?;
            }
        }
        self.column_options(table.columns.iter().flat_map(|column| &column.options))
    }

    pub(super) fn altered_table(&mut self, alter: &AlterTable) -> Result<(), ParseFailure> {
        for operation in &alter.operations {
            if let AlterTableOperation::AddConstraint { constraint: TableConstraint::ForeignKey(foreign), .. } = operation {
                self.foreign_key(foreign)?;
            }
            if let AlterTableOperation::AddColumn { column_def, .. } = operation {
                self.column_options(&column_def.options)?;
            }
        }
        Ok(())
    }

    fn column_options<'a>(&mut self, options: impl IntoIterator<Item = &'a ColumnOptionDef>) -> Result<(), ParseFailure> {
        for option in options {
            if let ColumnOption::ForeignKey(foreign) = &option.option {
                self.foreign_key(foreign)?;
            }
        }
        Ok(())
    }

    /// A trigger fires on one table, and it may refer to another for a constraint trigger. Its
    /// function is a routine, not a table, so it is examined and not recorded.
    pub(super) fn trigger(&mut self, trigger: &CreateTrigger) -> Result<(), ParseFailure> {
        self.examine(trigger.name.span())?;
        self.record(&trigger.table_name)?;
        if let Some(referenced) = &trigger.referenced_table_name {
            self.record(referenced)?;
        }
        match &trigger.exec_body {
            Some(body) => self.examine(body.func_desc.name.span()).map(|_| ()),
            None => Ok(()),
        }
    }

    fn foreign_key(&mut self, foreign: &ForeignKeyConstraint) -> Result<(), ParseFailure> {
        self.record(&foreign.foreign_table)
    }
}

pub(super) fn relation_declaration(statement: &Statement) -> Result<Option<Vec<String>>, ParseFailure> {
    let name = match statement {
        Statement::CreateTable(table) => &table.name,
        Statement::CreateView(view) => &view.name,
        Statement::CreateVirtualTable { name, .. } => name,
        Statement::CreateForeignTable(table) => &table.name,
        Statement::Query(query) => return Ok(select_into(query)),
        _ => return Ok(None),
    };
    parts(name).map(Some)
}

fn select_into(query: &Query) -> Option<Vec<String>> {
    let SetExpr::Select(select) = query.body.as_ref() else {
        return None;
    };
    match select.into.as_ref()?.targets.as_slice() {
        [Expr::Identifier(name)] => Some(vec![identifier(name)]),
        [Expr::CompoundIdentifier(names)] => Some(names.iter().map(identifier).collect()),
        _ => None,
    }
}
