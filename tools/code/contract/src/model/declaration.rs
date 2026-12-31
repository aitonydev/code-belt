use super::line_text::LineText;
use super::role::FileRole;
use super::symbol::SymbolName;
use super::usage::Usage;
use super::verdict::Holder;
use super::workspace::Span;
use serde::{Deserialize, Serialize};
use specta::Type;

/// One named thing in the code, as the compiler resolves it.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", try_from = "CodeSymbolOnTheWire")]
pub struct CodeSymbol {
    name: SymbolName,
    declarations: Vec<Declaration>,
}

impl CodeSymbol {
    /// Admits a symbol. It has at least one declaration: overloads and merged interfaces have
    /// several, and nothing without a declaration is a symbol of the workspace.
    pub fn new(name: SymbolName, declarations: Vec<Declaration>) -> Result<Self, String> {
        if declarations.is_empty() {
            return Err(format!("the symbol {name} has no declaration"));
        }
        Ok(Self { name, declarations })
    }

    pub const fn name(&self) -> &SymbolName {
        &self.name
    }

    /// Where the symbol is declared, in the order of file and position. Never empty.
    pub fn declarations(&self) -> &[Declaration] {
        &self.declarations
    }
}

/// The wire form of [`CodeSymbol`], before its rule is checked.
#[derive(Deserialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[specta(inline)]
struct CodeSymbolOnTheWire {
    name: SymbolName,
    /// Where the symbol is declared, in the order of file and position. Never empty.
    declarations: Vec<Declaration>,
}

impl TryFrom<CodeSymbolOnTheWire> for CodeSymbol {
    type Error = String;
    fn try_from(wire: CodeSymbolOnTheWire) -> Result<Self, Self::Error> {
        Self::new(wire.name, wire.declarations)
    }
}

/// A place where a symbol is introduced. Its span is the name, where it is declared.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Declaration {
    pub span: Span,
    pub line_text: LineText,
}

/// A place in a source file that the compiler resolves to the symbol. Its holder is the
/// declaration of its file that holds it, the innermost one; left out, it is at the top level
/// of its file.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Reference {
    pub span: Span,
    /// The local name that this reference spells, when it is not the name of the symbol:
    /// `hello` after `import { greet as hello }`. Left out: it spells the name of the symbol.
    pub alias: Option<String>,
    pub line_text: LineText,
    pub role: FileRole,
    pub usage: Usage,
    pub holder: Option<Holder>,
}
