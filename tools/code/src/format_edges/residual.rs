//! The places of the SQL files that may use a table or a column that no reader matched to it, so a
//! deletion answer names them: a statement that is read and not recorded, the body of a function,
//! and a name of the same table under another schema, which a `search_path` can make the same table.

use std::path::Path;

use code_contract::{FileTarget, Gap, WorkspacePath};

use crate::shown::Text;
use crate::syntax::formats::{Destination, Format, Wanted, unmatched_mentions};
use crate::workspace;

use super::catalog::{Catalog, File};
use super::consumers::table_of;
use super::matching::names;

const UNMATCHED: &str = "this SQL names the table or its column where Code Belt does not match a name to a declaration, as a function body or a statement it does not record does";
const OTHER_SCHEMA: &str = "this name is the table under another schema, which a search_path can make the same table";
const NOT_TOKENS: &str = "this SQL file could not be split into words, so Code Belt cannot say whether it names the table";

impl Catalog<'_> {
    /// A gap for each place of a SQL file that may name the target, or its table, and is unmatched,
    /// and for each reference to a table of the same name in another schema.
    pub(super) fn residual_gaps(&self, target: &FileTarget) -> Vec<Gap> {
        let Some(table) = table_of(target) else {
            return Vec::new();
        };
        let column = match target {
            FileTarget::SqlColumn { name, .. } => Some(name.trim_matches('"')),
            _ => None,
        };
        let wanted = Wanted { table: &table, column };
        let mut gaps = Vec::new();
        for (path, file) in &self.ready {
            if let Some(format) = Format::of(Path::new(path.as_str())).filter(|format| format.is_sql()) {
                gaps.extend(self.unmatched(path, (file, format), &wanted));
                gaps.extend(self.other_schemas(path, file, target, &table));
            }
        }
        gaps
    }

    fn unmatched(&self, path: &WorkspacePath, (file, format): (&File, Format), wanted: &Wanted<'_>) -> Option<Gap> {
        let project = workspace::sql_dialect(self.root, path, format);
        let places = unmatched_mentions(&file.source, project, &file.document, wanted);
        let text = Text::new(path, &file.source);
        let (reason, at) = match places {
            Ok(places) if places.is_empty() => return None,
            Ok(places) => (
                UNMATCHED,
                places
                    .iter()
                    .filter_map(|place| text.position(place.start).ok())
                    .collect(),
            ),
            Err(_) => (NOT_TOKENS, Vec::new()),
        };
        Some(crate::answer::no_verdict(
            path.clone(),
            at,
            reason.to_owned(),
        ))
    }

    fn other_schemas(&self, path: &WorkspacePath, file: &File, target: &FileTarget, table: &str) -> Option<Gap> {
        let text = Text::new(path, &file.source);
        let at: Vec<_> = file
            .document
            .links
            .iter()
            .filter(|link| {
                matches!(&link.target, Destination::Table(parts) | Destination::QueryTable(parts)
                    if parts.last().is_some_and(|last| last.eq_ignore_ascii_case(table)))
                    && !names(path, &link.target, target)
                    && self.resolve(path, &link.target).is_err()
            })
            .filter_map(|link| text.position(link.at.start).ok())
            .collect();
        (!at.is_empty()).then(|| crate::answer::no_verdict(path.clone(), at, OTHER_SCHEMA.to_owned()))
    }
}
