use serde::{Deserialize, Serialize};
use specta::Type;

/// What a reference does with the symbol, as the syntax tree says it. A use that the syntax does
/// not name is `other`: Code Belt does not guess.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Type, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Usage {
    /// The name in an import statement.
    Import,
    /// The name in an import statement that binds it under another name: `greet` in
    /// `import { greet as hello }`.
    ImportUnderAnotherName,
    /// The local name that an import or a pattern binds to the symbol: `hello` above.
    AliasBinding,
    /// The name in `export { name } from`: the file exports the symbol of another module.
    ReExport,
    /// The name in an `export { name }` of the declaring file.
    Export,
    /// The callee of a call, directly or as the member of an object.
    Call,
    /// The callee of `new`.
    Construct,
    /// A name in a type.
    Type,
    /// Any other use: a read, a write, an argument, a member that is not called.
    Other,
}

impl std::str::FromStr for Usage {
    type Err = String;
    fn from_str(text: &str) -> Result<Self, Self::Err> {
        serde_json::from_value(serde_json::Value::String(text.to_owned())).map_err(|error| error.to_string())
    }
}
