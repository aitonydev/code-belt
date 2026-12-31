//! Format target identities and whether a name or link can name them.

use code_contract::{FileTarget, SymbolName, WorkspacePath};

use crate::syntax::formats::{
    Destination,
    link::{DocumentTarget, document_target},
    names, table_name,
};

pub(super) fn names_match(parts: &[&str], name: &SymbolName) -> bool {
    let wanted = name.parts();
    parts.len() >= wanted.len()
        && parts
            .iter()
            .rev()
            .zip(wanted.iter().rev())
            .all(|(part, wanted)| names::encode(ait_core::redact::redact(part).text()) == *wanted)
}

pub(super) fn matches_target(observed: &FileTarget, asked: &FileTarget) -> bool {
    matches!((observed, asked), (FileTarget::Anchor { file, .. }, FileTarget::File { file: asked }) if file == asked)
        || observed == asked
}

/// Whether a link may name the target: a style name by its kind and spelling, and any other
/// destination as `may_name` says.
pub(super) fn names(source: &WorkspacePath, destination: &Destination, target: &FileTarget) -> bool {
    match destination {
        Destination::StyleName(kind, name) => super::style::style_target(target)
            .is_some_and(|(asked, spelled)| asked == *kind && spelled == ait_core::redact::redact(name).text()),
        Destination::DynamicStyleName(kind, prefix) => super::style::style_target(target)
            .is_some_and(|(asked, spelled)| asked == *kind && spelled.starts_with(prefix.as_str())),
        _ => may_name(source, destination, target),
    }
}

fn may_name(source: &WorkspacePath, destination: &Destination, target: &FileTarget) -> bool {
    match (destination, target) {
        (Destination::Link(link), FileTarget::File { file }) => {
            matches!(document_target(source, link), DocumentTarget::Local { file: path, .. } if &path == file)
        }
        (Destination::Link(link), FileTarget::Anchor { file, anchor: name }) => {
            matches!(document_target(source, link), DocumentTarget::Local { file: path, anchor: Some(anchor) } if (&path, &anchor) == (file, name))
        }
        (Destination::CustomProperty(name), FileTarget::CssCustomProperty { name: symbol, .. }) => {
            ait_core::redact::redact(name).text() == symbol
        }
        (Destination::Table(parts) | Destination::QueryTable(parts), FileTarget::SqlTable { name, .. }) => {
            table_spellings(parts).any(|spelling| ait_core::redact::redact(&spelling).text() == name)
        }
        (Destination::Column { table, name } | Destination::MissingColumn { table, name }, FileTarget::SqlColumn { .. }) => {
            column_target(source, table, name) == *target
        }
        (Destination::UnresolvedColumn(_), FileTarget::SqlColumn { .. }) => true,
        _ => false,
    }
}

/// The names a table reference may declare: as written, and without the schema `public` that
/// PostgreSQL searches by default (Drizzle writes `"public"."teams"` for a table declared as
/// `teams`). Any other schema stays part of the name, so it names only a declaration that carries it.
pub(super) fn table_spellings(parts: &[String]) -> impl Iterator<Item = String> {
    let unqualified = match parts {
        [schema, rest @ ..] if !rest.is_empty() && schema == "public" => Some(table_name(rest)),
        _ => None,
    };
    std::iter::once(table_name(parts)).chain(unqualified)
}

pub(super) fn column_target(file: &WorkspacePath, table: &str, name: &str) -> FileTarget {
    FileTarget::SqlColumn {
        file: file.clone(),
        table: ait_core::redact::redact(table).text().to_owned(),
        name: ait_core::redact::redact(name).text().to_owned(),
    }
}
