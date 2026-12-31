//! The language of a file, read from its extension. Every reader of a file asks this one table.

use std::path::Path;

use code_contract::LanguageName;

const LANGUAGES: [(LanguageName, &[&str]); 14] = [
    (LanguageName::TypeScript, &["ts", "tsx", "mts", "cts"]),
    (LanguageName::JavaScript, &["js", "jsx", "mjs", "cjs"]),
    (LanguageName::Rust, &["rs"]),
    (LanguageName::Python, &["py", "pyi"]),
    (LanguageName::Go, &["go"]),
    (LanguageName::Java, &["java"]),
    (LanguageName::Ruby, &["rb", "rake", "gemspec", "ru"]),
    (LanguageName::Bash, &["sh", "bash"]),
    (LanguageName::Html, &["html", "htm"]),
    (LanguageName::Css, &["css"]),
    (LanguageName::Sql, &["sql"]),
    (LanguageName::Json, &["json"]),
    (LanguageName::Yaml, &["yaml", "yml"]),
    (LanguageName::Markdown, &["md", "markdown"]),
];

/// The language of the file with this name, or `None` when no language owns its extension.
pub(crate) fn of(path: &Path) -> Option<LanguageName> {
    of_extension(path.extension()?.to_str()?)
}

/// The language that an extension names, ignoring case: `RS` is Rust, and a fence label such as
/// `yml` in Markdown names YAML.
pub(crate) fn of_extension(extension: &str) -> Option<LanguageName> {
    LANGUAGES
        .into_iter()
        .find(|(_, extensions)| {
            extensions
                .iter()
                .any(|known| extension.eq_ignore_ascii_case(known))
        })
        .map(|(name, _)| name)
}

#[cfg(test)]
mod tests;
