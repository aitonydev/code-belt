//! The declarations of a file and of a symbol, as the syntax tree says them: a kind, an export, a
//! head and lines for each, with the declarations that each holds.

use std::num::NonZeroU32;

use serde::{Deserialize, Serialize};
use specta::Type;

use super::embedded::EmbeddedRegion;
use super::source::{DeclarationSources, ReExportSources};
use crate::model::{LineText, Span, SymbolName, WorkspacePath};

/// What kind of thing a declaration introduces, as the syntax tree says it.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Type, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SymbolKind {
    Function,
    Class,
    Struct,
    Trait,
    Implementation,
    Interface,
    Enum,
    TypeAlias,
    Namespace,
    /// A name that `const`, `let` or `var` binds, or a parameter.
    Variable,
    Method,
    Property,
    Getter,
    Setter,
    EnumMember,
    /// A name that is declared inside the body of a function: a local variable or a parameter.
    Local,
    Anchor,
    Element,
    Selector,
    CustomProperty,
    /// The name of a CSS `@keyframes` rule.
    Keyframes,
    /// An id that a CSS selector names.
    Id,
    Key,
    Heading,
    Table,
    Column,
    Index,
}

/// The first and the last line of a declaration, both included.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Lines {
    #[specta(type = ait_core::PositiveU32)]
    pub first: NonZeroU32,
    #[specta(type = ait_core::PositiveU32)]
    pub last: NonZeroU32,
}

/// One declaration of a symbol, with what the syntax tree says about it. Its span is the name,
/// where it is declared; its lines are those of the whole declaration, its body included.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ShownDeclaration {
    pub span: Span,
    pub kind: SymbolKind,
    /// Whether the file exports it: an `export` before it, an `export default`, or a name in an
    /// `export { }` of the same file. A member is exported when its holder is.
    pub exported: bool,
    /// The head of the declaration: its text from its first character to the start of its
    /// body, on one line, with the spaces of a line break made one.
    pub signature: LineText,
    /// The language server's detail for this symbol, when it supplies one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    pub lines: Lines,
    /// Present for Rust declarations; other language providers have their own evidence model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sources: Option<DeclarationSources>,
    /// Tags returned by the language server, such as `deprecated`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
}

/// One declaration of a file, with the declarations that it holds. Its name is the name inside
/// the file, from the outermost holder inwards.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Outlined {
    pub name: SymbolName,
    pub declaration: ShownDeclaration,
    /// The members of a class, an interface, an enum or a type alias, and the declarations of a
    /// namespace, in the order of position.
    #[expect(
        clippy::use_self,
        reason = "Specta rc.28 cannot expand recursive Self in its Type derive; the explicit owner preserves the same Rust and Serde type"
    )]
    pub members: Vec<Outlined>,
}

/// One name that an import statement binds in the file. Its span is the local name, where the
/// import binds it.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Imported {
    pub span: Span,
    pub local: String,
    /// The name that the other module exports: `default`, `*` for a namespace import, or the
    /// name before `as`. Left out: it is the local name.
    pub imported: Option<String>,
    /// The module, as the statement spells it: `./store`, `@core/index`.
    pub from: String,
    /// Whether the import is of types only: `import type`.
    pub type_only: bool,
}

/// One name that the file exports from another module without declaring it.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ReExported {
    pub span: Span,
    /// The exported name, or `*` for `export * from`.
    pub name: String,
    /// The module, as the statement spells it.
    pub from: String,
    /// The name exported by the source module before this file's alias.
    #[serde(default)]
    pub original: String,
    /// Present for Rust re-exports, which use syntax when the language server does not supply
    /// this relationship.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sources: Option<ReExportSources>,
}

/// One declaration of a symbol with its source text.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SourcedDeclaration {
    pub declaration: ShownDeclaration,
    /// The text of the lines of the declaration, as the file holds them, with a line ending
    /// after each line but the last.
    pub source: String,
}

/// A symbol as `show` gives it.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ShownSymbol {
    pub name: SymbolName,
    /// Every declaration of the symbol, in the order of position. Never empty.
    pub declarations: Vec<SourcedDeclaration>,
}

/// A file as `show` gives it.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FileOutline {
    pub file: WorkspacePath,
    /// The declarations at the top level of the file, in the order of position.
    pub declarations: Vec<Outlined>,
    pub imports: Vec<Imported>,
    pub re_exports: Vec<ReExported>,
    /// Public package entry names and every source target selected by `package.json`.
    #[serde(default)]
    pub package_entry_points: std::collections::BTreeMap<String, Vec<String>>,
    /// The templates of the file that hold SQL, in the order of position.
    pub regions: Vec<EmbeddedRegion>,
}
