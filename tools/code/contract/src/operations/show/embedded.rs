//! The templates of a file that hold SQL, and what `show` read of each one: its tables and their columns.

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::model::{LanguageName, Span};

/// One template of the file that holds SQL. Its span is the whole template, backticks included.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EmbeddedRegion {
    pub language: LanguageName,
    pub span: Span,
    pub reading: EmbeddedReading,
}

/// What `show` read of an embedded template: its tables and the columns of each, or the reason
/// it did not read it. A reason is always a named gap of the answer, so the answer is incomplete.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum EmbeddedReading {
    Read {
        tables: Vec<EmbeddedName>,
        columns: Vec<EmbeddedColumn>,
    },
    NotRead {
        reason: String,
    },
}

/// One table of an embedded template. Its span is the name, where the SQL declares it.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EmbeddedName {
    pub name: String,
    pub span: Span,
}

/// One column of a table of an embedded template. Its span is the name of the column.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EmbeddedColumn {
    pub table: String,
    pub name: String,
    pub span: Span,
}
