//! The supertypes and the subtypes of a type, as its language provider gives them.

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::model::Span;

/// The kind of a type in a hierarchy. Every kind that is not a class, an interface, a struct or
/// an enum is `Other`.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum HierarchyKind {
    Class,
    Interface,
    Struct,
    Enum,
    Other,
}

/// One type of a hierarchy, placed at its name.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HierarchyType {
    pub name: String,
    pub kind: HierarchyKind,
    /// The span of the name of the type, where the type is declared.
    pub span: Span,
}

/// The supertypes and the subtypes of one type, in the order the provider gives them.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TypeHierarchy {
    pub supertypes: Vec<HierarchyType>,
    pub subtypes: Vec<HierarchyType>,
}
