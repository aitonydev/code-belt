//! The names that DROP, GRANT, REVOKE and COMMENT ON take. The visitor of `sqlparser` does not reach
//! them, because it cannot visit a list of names, or a name that is a table only for some object
//! types. Each enum is matched without a wildcard, so that a new variant forces a decision here.

use sqlparser::ast::{CommentObject, GrantObjects, ObjectName, ObjectType, Spanned, Statement};
use sqlparser::tokenizer::Span;

use super::parts;
use super::refs::Tables;
use crate::syntax::formats::ParseFailure;

const SCHEMA_WIDE: &str =
    "GRANT or REVOKE on every table or view of a schema names no single table, and Code Belt cannot list them";
const COLUMN_WITHOUT_TABLE: &str = "COMMENT ON COLUMN names a column with no table before it";

impl Tables<'_> {
    pub(super) fn object_statement(&mut self, statement: &Statement) -> Result<(), ParseFailure> {
        match statement {
            Statement::Drop { object_type, names, table, .. } => {
                self.dropped(*object_type, names)?;
                table.as_ref().map_or(Ok(()), |table| self.record(table))
            }
            Statement::DropTrigger(trigger) => {
                self.examine(trigger.trigger_name.span())?;
                trigger
                    .table_name
                    .as_ref()
                    .map_or(Ok(()), |table| self.record(table))
            }
            Statement::Grant(grant) => grant
                .objects
                .as_ref()
                .map_or(Ok(()), |objects| self.granted(objects)),
            Statement::Revoke(revoke) => revoke
                .objects
                .as_ref()
                .map_or(Ok(()), |objects| self.granted(objects)),
            Statement::Comment { object_type, object_name, .. } => self.commented(*object_type, object_name),
            _ => Ok(()),
        }
    }

    fn dropped(&mut self, object_type: ObjectType, names: &[ObjectName]) -> Result<(), ParseFailure> {
        match object_type {
            ObjectType::Table | ObjectType::ForeignTable | ObjectType::View | ObjectType::MaterializedView => {
                names.iter().try_for_each(|name| self.record(name))
            }
            ObjectType::Collation
            | ObjectType::Index
            | ObjectType::Schema
            | ObjectType::Database
            | ObjectType::Role
            | ObjectType::Group
            | ObjectType::Sequence
            | ObjectType::Stage
            | ObjectType::Type
            | ObjectType::User
            | ObjectType::Stream
            | ObjectType::Warehouse => self.examine_all(names),
        }
    }

    fn granted(&mut self, objects: &GrantObjects) -> Result<(), ParseFailure> {
        match objects {
            GrantObjects::Tables(names) | GrantObjects::Views(names) => names.iter().try_for_each(|name| self.record(name)),
            GrantObjects::AllTablesInSchema { schemas }
            | GrantObjects::AllViewsInSchema { schemas }
            | GrantObjects::AllMaterializedViewsInSchema { schemas }
            | GrantObjects::AllExternalTablesInSchema { schemas }
            | GrantObjects::FutureTablesInSchema { schemas }
            | GrantObjects::FutureViewsInSchema { schemas }
            | GrantObjects::FutureExternalTablesInSchema { schemas }
            | GrantObjects::FutureMaterializedViewsInSchema { schemas } => self.schema_wide(schemas),
            GrantObjects::AllSequencesInSchema { schemas: names }
            | GrantObjects::AllFunctionsInSchema { schemas: names }
            | GrantObjects::AllProceduresInSchema { schemas: names }
            | GrantObjects::AllRoutinesInSchema { schemas: names }
            | GrantObjects::FutureSequencesInSchema { schemas: names }
            | GrantObjects::FutureSchemasInDatabase { databases: names }
            | GrantObjects::Databases(names)
            | GrantObjects::Schemas(names)
            | GrantObjects::Sequences(names)
            | GrantObjects::Warehouses(names)
            | GrantObjects::Integrations(names)
            | GrantObjects::ResourceMonitors(names)
            | GrantObjects::Users(names)
            | GrantObjects::ComputePools(names)
            | GrantObjects::Connections(names)
            | GrantObjects::FailoverGroup(names)
            | GrantObjects::ReplicationGroup(names)
            | GrantObjects::ExternalVolumes(names) => self.examine_all(names),
            GrantObjects::Procedures(routines) | GrantObjects::Functions(routines) | GrantObjects::Routines(routines) => {
                self.examine_all(routines.iter().map(|routine| &routine.name))
            }
        }
    }

    /// Every table of a schema is named by the schema, so the schema names no table here.
    fn schema_wide(&mut self, schemas: &[ObjectName]) -> Result<(), ParseFailure> {
        self.examine_all(schemas)?;
        match schemas.first() {
            Some(first) => self.note_unread(first.span(), SCHEMA_WIDE),
            None => Ok(()),
        }
    }

    fn commented(&mut self, object_type: CommentObject, name: &ObjectName) -> Result<(), ParseFailure> {
        match object_type {
            CommentObject::Table | CommentObject::ForeignTable | CommentObject::View | CommentObject::MaterializedView => {
                self.record(name)
            }
            CommentObject::Column => self.column(name),
            CommentObject::Collation
            | CommentObject::Database
            | CommentObject::Domain
            | CommentObject::Extension
            | CommentObject::Function
            | CommentObject::Index
            | CommentObject::Procedure
            | CommentObject::Role
            | CommentObject::Schema
            | CommentObject::Sequence
            | CommentObject::Type
            | CommentObject::User => self.examine(name.span()).map(|_| ()),
        }
    }

    /// A column is named with its table before it: `COMMENT ON COLUMN s.t.c` names the table `s.t`.
    fn column(&mut self, name: &ObjectName) -> Result<(), ParseFailure> {
        self.examine(name.span())?;
        let [owner @ .., _] = name.0.as_slice() else {
            return self.note_unread(name.span(), COLUMN_WITHOUT_TABLE);
        };
        let Some(last_owner) = owner.last() else {
            return self.note_unread(name.span(), COLUMN_WITHOUT_TABLE);
        };
        let table = Span::new(name.span().start, last_owner.span().end);
        let table_name = ObjectName(owner.to_vec());
        self.link_span(table, parts(&table_name)?)
    }
}
