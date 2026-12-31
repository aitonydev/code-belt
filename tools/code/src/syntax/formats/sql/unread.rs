//! The cross-check of the table references. Tree-sitter marks each object name in a statement, and
//! the reader must have examined every name that sits directly under one of the statements below.
//! A name the reader never examined becomes an unread construct, so an answer never looks complete
//! while a table is left unread.

use std::collections::HashSet;
use std::ops::Range;

use sqlparser::ast::Statement;

use tree_sitter::Node;

use crate::syntax::formats::Unread;
use crate::syntax::tree;

/// Each statement kind whose direct object names are read as tables, views or indexes, with the
/// words that name the statement in a reason. A statement kind that `sqlparser` reads only in part
/// is listed too, so that the part it leaves out is reported.
const TABLE_POSITIONS: [(&str, &str); 14] = [
    ("grant_statement", "GRANT"),
    ("revoke_statement", "REVOKE"),
    ("comment_statement", "COMMENT ON"),
    ("drop_table", "DROP TABLE"),
    ("drop_view", "DROP VIEW"),
    ("drop_materialized_view", "DROP MATERIALIZED VIEW"),
    ("drop_index", "DROP INDEX"),
    ("create_table", "CREATE TABLE"),
    ("create_view", "CREATE VIEW"),
    ("create_index", "CREATE INDEX"),
    ("create_trigger", "CREATE TRIGGER"),
    ("alter_table", "ALTER TABLE"),
    ("alter_view", "ALTER VIEW"),
    ("rename_object", "RENAME TO"),
];

pub(super) fn unread(root: Node<'_>, examined: &HashSet<(usize, usize)>, unchecked: &[Range<usize>]) -> Vec<Unread> {
    tree::nodes(root)
        .filter(|node| node.kind() == "object_reference")
        .filter(|node| {
            !unchecked
                .iter()
                .any(|whole| whole.contains(&node.start_byte()))
        })
        .filter_map(|node| {
            let parent = node.parent()?;
            let (_, statement) = TABLE_POSITIONS
                .iter()
                .find(|(kind, _)| *kind == parent.kind())?;
            let at = node.byte_range();
            (!examined.contains(&(at.start, at.end)))
                .then(|| Unread { reason: format!("{statement} names this object, which Code Belt does not read here"), at })
        })
        .collect()
}

/// The places where the grammar could not read the text: its error and missing nodes.
pub(super) fn misread(root: Node<'_>) -> Vec<Range<usize>> {
    if !root.has_error() {
        return Vec::new();
    }
    tree::nodes(root)
        .filter(|node| node.is_error() || node.is_missing())
        .map(|node| node.byte_range())
        .collect()
}

/// A statement the grammar misread cannot be cross-checked. Its names are all read when sqlparser
/// reads this kind of statement whole; any other kind is an unread construct.
pub(super) fn unchecked(statement: &Statement, whole: &Range<usize>) -> Option<Unread> {
    let read_whole = matches!(
        statement,
        Statement::CreateTable(_) | Statement::CreateIndex(_) | Statement::AlterTable(_) | Statement::CreateView(_)
    );
    (!read_whole).then(|| Unread {
        at: whole.clone(),
        reason: "tree-sitter-sequel 0.3.13 misreads this statement, so its names are not cross-checked".to_owned(),
    })
}
