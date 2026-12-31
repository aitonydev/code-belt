//! What a link, a custom property or a table names: a file, an anchor, or the one declaration of
//! that name in the workspace.

use code_contract::{FileTarget, Refusal, WorkspacePath};

use crate::syntax::formats::{
    Destination, Format, Item, Kind, Link,
    link::{DocumentTarget, document_target},
    may_name_relation, table_name,
};
use crate::workspace;

use super::catalog::Catalog;
use super::matching::{column_target, table_spellings};

#[derive(Debug)]
pub(super) struct Unresolved {
    pub(super) reason: String,
    pub(super) missing_target: Option<Box<FileTarget>>,
}

impl From<String> for Unresolved {
    fn from(reason: String) -> Self {
        Self { reason, missing_target: None }
    }
}

impl Unresolved {
    pub(super) fn refusal(self, file: &WorkspacePath) -> Refusal {
        match self.missing_target {
            Some(target) => Refusal::FormatTargetMissing { target: *target },
            None => Refusal::TargetFileNotRead { file: file.clone(), reason: self.reason },
        }
    }
}

impl Catalog<'_> {
    /// The declarations that a destination names: none for a link outside the workspace, one for a
    /// file, an anchor or a table, and every declaration of a custom property, which the cascade
    /// chooses among at run time.
    pub(super) fn resolve(&self, from: &WorkspacePath, target: &Destination) -> Result<Vec<FileTarget>, Unresolved> {
        match target {
            Destination::Link(link) => self.document_target(from, link).map(Vec::from_iter),
            Destination::CustomProperty(_) | Destination::StyleName(..) | Destination::DynamicStyleName(..) => {
                self.style_declarations(target)
            }
            Destination::Table(parts) => self.table(parts).map(|table| vec![table]),
            Destination::QueryTable(name) => self.query_table(from, name).map(|table| vec![table]),
            Destination::Column { table, name } => self.column(from, table, name).map(|column| vec![column]),
            Destination::MissingColumn { .. } | Destination::UnresolvedColumn(_) => Err(self.refused(from, target)),
        }
    }

    /// Why a column that SQL cannot place names no declaration.
    fn refused(&self, from: &WorkspacePath, target: &Destination) -> Unresolved {
        match target {
            Destination::MissingColumn { table, name } => self.missing_column(from, table, name),
            Destination::UnresolvedColumn(reason) => (*reason).to_owned().into(),
            _ => "the destination names a declaration".to_owned().into(),
        }
    }

    fn document_target(&self, from: &WorkspacePath, link: &str) -> Result<Option<FileTarget>, Unresolved> {
        match document_target(from, link) {
            DocumentTarget::External => Ok(None),
            DocumentTarget::Unresolved => Err("the link has no admitted path inside the workspace"
                .to_owned()
                .into()),
            DocumentTarget::Local { file, anchor: None } => {
                workspace::admitted_path(self.root, &file).map_err(|reason| self.unread_document(&file, reason))?;
                Ok(Some(FileTarget::File { file }))
            }
            DocumentTarget::Local { file, anchor: Some(anchor) } => self.anchor(&file, &anchor).map(Some),
        }
    }

    pub(super) fn anchor(&self, file: &WorkspacePath, anchor: &str) -> Result<FileTarget, Unresolved> {
        let at = self
            .file(file)
            .ok_or_else(|| self.unread_document(file, "the document of the anchor was not read".to_owned()))?;
        let count = at
            .document
            .declarations()
            .into_iter()
            .filter(|(_, item)| matches!(item.kind, Kind::Anchor | Kind::Heading) && item.name == anchor)
            .count();
        let partially_read = !at.document.fully_read();
        let supplies_anchors = Format::of(std::path::Path::new(file.as_str()))
            .is_some_and(|format| [Format::HTML, Format::MARKDOWN].contains(&format));
        let target = || FileTarget::Anchor { file: file.clone(), anchor: ait_core::redact::redact(anchor).text().to_owned() };
        match (count, partially_read, supplies_anchors) {
            (0, true, _) => Err("the anchor was not found in a partially read document"
                .to_owned()
                .into()),
            (0, false, false) => Err("this format does not supply anchor names".to_owned().into()),
            (0, false, true) => Err(Unresolved {
                reason: "the anchor is missing from the document".to_owned(),
                missing_target: (!anchor.is_empty()).then(|| Box::new(target())),
            }),
            (1, _, _) => Ok(target()),
            _ => Err("the anchor has multiple declarations in the document"
                .to_owned()
                .into()),
        }
    }

    fn unread_document(&self, file: &WorkspacePath, reason: String) -> Unresolved {
        Unresolved {
            reason,
            missing_target: (workspace::missing_file(self.root, file) == Ok(true))
                .then(|| Box::new(FileTarget::File { file: file.clone() })),
        }
    }

    fn column(&self, file: &WorkspacePath, table: &str, name: &str) -> Result<FileTarget, Unresolved> {
        let target = column_target(file, table, name);
        let source = self
            .file(file)
            .ok_or_else(|| "the SQL column's migration was not read".to_owned())?;
        let mut candidates = source
            .document
            .declarations()
            .into_iter()
            .filter(|(parts, item)| {
                matches!((item.kind, parts.as_slice()), (Kind::Column, [table, name])
                if column_target(file, table, name) == target)
            });
        if candidates.next().is_some() && candidates.next().is_none() {
            Ok(target)
        } else {
            Err(
                "the SQL column target does not identify exactly one declaration"
                    .to_owned()
                    .into(),
            )
        }
    }

    fn missing_column(&self, file: &WorkspacePath, table: &str, name: &str) -> Unresolved {
        Unresolved {
            reason: "the qualified SQL column is absent at this statement in the migration".to_owned(),
            missing_target: self
                .file(file)
                .filter(|source| !table.is_empty() && !name.is_empty() && source.document.fully_read())
                .map(|_| Box::new(column_target(file, table, name))),
        }
    }

    fn query_table(&self, file: &WorkspacePath, parts: &[String]) -> Result<FileTarget, Unresolved> {
        let name = table_name(parts);
        self.table(parts).map_err(|mut failure| {
            let absent = self.ready.values().all(|source| {
                source
                    .document
                    .sql_relation_names
                    .iter()
                    .all(|declared| !may_name_relation(parts, declared))
            });
            if absent && !name.is_empty() && self.inventory.is_some() && self.gaps.is_empty() {
                failure.missing_target = Some(Box::new(FileTarget::SqlTable {
                    file: file.clone(),
                    name: ait_core::redact::redact(&name).text().to_owned(),
                }));
            }
            failure
        })
    }

    /// The one declaration of a table, under the name as written, else under its spelling without
    /// the default schema.
    fn table(&self, parts: &[String]) -> Result<FileTarget, Unresolved> {
        let mut spellings = table_spellings(parts);
        let written = spellings.next().unwrap_or_default();
        let first = self.symbol(Kind::Table, &written);
        spellings
            .map(|spelling| self.symbol(Kind::Table, &spelling))
            .fold(first, Result::or)
    }

    fn symbol(&self, kind: Kind, raw: &str) -> Result<FileTarget, Unresolved> {
        let mut candidates = self.ready.iter().flat_map(|(path, file)| {
            file.document
                .declarations()
                .into_iter()
                .filter(move |(_, item)| item.kind == kind && item.name == raw)
                .map(move |(_, item)| (path, item))
        });
        let (Some((path, item)), None) = (candidates.next(), candidates.next()) else {
            return Err(
                "the workspace does not have exactly one declaration of this name"
                    .to_owned()
                    .into(),
            );
        };
        declared_target(path, item).ok_or_else(|| "the declaration has no format target".to_owned().into())
    }
}

pub(super) fn linked_document(source: &WorkspacePath, link: &Link) -> Option<WorkspacePath> {
    let Destination::Link(link) = &link.target else {
        return None;
    };
    match document_target(source, link) {
        DocumentTarget::Local { file, anchor: Some(_) } => Some(file),
        _ => None,
    }
}

pub(super) fn declared_target(file: &WorkspacePath, item: &Item) -> Option<FileTarget> {
    let name = ait_core::redact::redact(&item.name).text().to_owned();
    let file = file.clone();
    match item.kind {
        Kind::CustomProperty => Some(FileTarget::CssCustomProperty { file, name }),
        Kind::Class => Some(FileTarget::CssClass { file, name }),
        Kind::Id => Some(FileTarget::CssId { file, name }),
        Kind::Keyframes => Some(FileTarget::CssKeyframes { file, name }),
        Kind::Table => Some(FileTarget::SqlTable { file, name }),
        _ => None,
    }
}
