use serde::{Deserialize, Serialize};
use specta::Type;

/// A language or format named by a request or by the evidence matrix.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum LanguageName {
    TypeScript,
    JavaScript,
    Rust,
    Python,
    Go,
    Java,
    Ruby,
    Bash,
    Html,
    Css,
    Sql,
    Json,
    Yaml,
    Markdown,
}

impl LanguageName {
    /// Every language that Code Belt reads, in the order of the contract.
    pub const ALL: [Self; 14] = [
        Self::TypeScript,
        Self::JavaScript,
        Self::Rust,
        Self::Python,
        Self::Go,
        Self::Java,
        Self::Ruby,
        Self::Bash,
        Self::Html,
        Self::Css,
        Self::Sql,
        Self::Json,
        Self::Yaml,
        Self::Markdown,
    ];

    /// The name that a caller writes for each language, with the language it names.
    const NAMED: [(Self, &'static str); 14] = [
        (Self::TypeScript, "typescript"),
        (Self::JavaScript, "javascript"),
        (Self::Rust, "rust"),
        (Self::Python, "python"),
        (Self::Go, "go"),
        (Self::Java, "java"),
        (Self::Ruby, "ruby"),
        (Self::Bash, "bash"),
        (Self::Html, "html"),
        (Self::Css, "css"),
        (Self::Sql, "sql"),
        (Self::Json, "json"),
        (Self::Yaml, "yaml"),
        (Self::Markdown, "markdown"),
    ];

    /// The name that a caller writes for this language, as its wire form gives it.
    #[must_use]
    pub fn name(self) -> &'static str {
        Self::NAMED
            .iter()
            .find(|(language, _)| *language == self)
            .map_or_else(
                || unreachable!("every language has a name"),
                |(_, name)| *name,
            )
    }

    /// The language that a caller's name gives, or `None` when Code Belt does not read that language.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|language| language.name() == name)
    }
}
