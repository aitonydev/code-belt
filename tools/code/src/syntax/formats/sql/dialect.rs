//! The SQL dialect of a file, as its project declares it. An ORM or SQL tool names its database in
//! its own configuration, so Code Belt takes the dialect from there and never guesses it from the SQL.
//! A file's own `-- dialect:` line comes first; then the nearest folder, from the file's own up to
//! the workspace root, whose configuration declares one. Two configurations of one folder that
//! disagree declare nothing.

use std::path::Path;

use code_contract::WorkspacePath;
use sqlparser::dialect::{Dialect, MySqlDialect, PostgreSqlDialect, SQLiteDialect};

/// A dialect that sqlparser reads.
#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub(crate) enum SqlDialect {
    Postgres,
    Sqlite,
    MySql,
}

impl SqlDialect {
    /// The dialect a configuration value names, in the spellings of the tools that declare one.
    pub(crate) fn named(name: &str) -> Option<Self> {
        match name.to_ascii_lowercase().as_str() {
            "postgresql" | "postgres" | "cockroachdb" | "supabase" => Some(Self::Postgres),
            "sqlite" | "sqlite3" | "turso" | "libsql" | "d1" => Some(Self::Sqlite),
            "mysql" | "mysql2" | "mariadb" | "trilogy" | "singlestore" => Some(Self::MySql),
            _ => None,
        }
    }

    pub(super) fn parser(self) -> Box<dyn Dialect> {
        match self {
            Self::Postgres => Box::new(PostgreSqlDialect {}),
            Self::Sqlite => Box::new(SQLiteDialect {}),
            Self::MySql => Box::new(MySqlDialect {}),
        }
    }
}

/// How one configuration file declares the database, read from its text.
struct Declaration {
    files: &'static [&'static str],
    read: fn(&str) -> Option<&str>,
}

const DECLARATIONS: &[Declaration] = &[
    // drizzle-kit: `dialect: "postgresql"` in the object its config exports.
    Declaration {
        files: &[
            "drizzle.config.ts",
            "drizzle.config.mts",
            "drizzle.config.js",
            "drizzle.config.mjs",
            "drizzle.config.cjs",
        ],
        read: |text| quoted_after(text, "dialect", ':'),
    },
    // Prisma: `provider = "postgresql"` in the datasource block.
    Declaration {
        files: &["schema.prisma", "prisma/schema.prisma"],
        read: |text| {
            text.split_once("datasource")
                .and_then(|(_, rest)| quoted_after(rest, "provider", '='))
        },
    },
    // sqlc: `engine: "postgresql"` of its SQL packages.
    Declaration { files: &["sqlc.yaml", "sqlc.yml", "sqlc.json"], read: |text| quoted_after(text, "engine", ':') },
    // SQLFluff: `dialect = postgres` in its `[sqlfluff]` section.
    Declaration { files: &[".sqlfluff"], read: |text| bare_after(text, "dialect", '=') },
    // Rails: `adapter: postgresql` of its database configuration.
    Declaration { files: &["config/database.yml"], read: |text| bare_after(text, "adapter", ':') },
    // Supabase runs PostgreSQL only.
    Declaration { files: &["supabase/config.toml"], read: |_| Some("supabase") },
];

/// What the configurations of one folder say of the database.
enum Declared {
    Dialect(SqlDialect),
    /// They name a database sqlparser does not read, or disagree.
    Unreadable,
}

/// The dialect the project of `file` declares, reading each configuration through `text`.
pub(crate) fn declared(file: &WorkspacePath, text: &dyn Fn(&WorkspacePath) -> Option<String>) -> Option<SqlDialect> {
    match Path::new(file.as_str())
        .ancestors()
        .skip(1)
        .find_map(|folder| in_folder(folder, text))?
    {
        Declared::Dialect(dialect) => Some(dialect),
        Declared::Unreadable => None,
    }
}

/// What the configurations of one folder declare; None when it holds none.
fn in_folder(folder: &Path, text: &dyn Fn(&WorkspacePath) -> Option<String>) -> Option<Declared> {
    let named: Vec<Option<SqlDialect>> = DECLARATIONS
        .iter()
        .flat_map(|declaration| {
            declaration
                .files
                .iter()
                .map(move |name| (declaration, name))
        })
        .filter_map(|(declaration, name)| {
            let path = WorkspacePath::parse(folder.join(name).to_str()?).ok()?;
            let source = uncommented(&text(&path)?);
            Some((declaration.read)(&source).and_then(SqlDialect::named))
        })
        .collect();
    let first = *named.first()?;
    Some(
        first
            .filter(|dialect| named.iter().all(|other| *other == Some(*dialect)))
            .map_or(Declared::Unreadable, Declared::Dialect),
    )
}

/// The text with each comment (`//` and `/* */` of a script or a schema, `#` of a configuration)
/// blanked outside quotes, so that a key a comment mentions declares nothing. Line ends stay.
fn uncommented(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    let mut quote = None;
    let mut before = '\n';
    while let Some(next) = rest.chars().next() {
        let Some(length) = comment_length(rest, before).filter(|_| quote.is_none()) else {
            out.push(next);
            quote = quoted(quote, next);
            before = next;
            rest = &rest[next.len_utf8()..];
            continue;
        };
        out.extend(
            rest[..length]
                .chars()
                .map(|c| if c == '\n' { '\n' } else { ' ' }),
        );
        before = ' ';
        rest = &rest[length..];
    }
    out
}

/// Whether the text is inside a quote after this character.
const fn quoted(quote: Option<char>, next: char) -> Option<char> {
    match quote {
        None if matches!(next, '"' | '\'' | '`') => Some(next),
        Some(open) if open == next => None,
        other => other,
    }
}

/// The bytes of the comment that starts the text: `//` and `#` (after a space or a line start) to
/// the line end, `/*` through its `*/` or the end of the text.
fn comment_length(text: &str, before: char) -> Option<usize> {
    if let Some(body) = text.strip_prefix("/*") {
        return Some(body.find("*/").map_or(text.len(), |end| end + 4));
    }
    let line = text.starts_with("//") || (text.starts_with('#') && before.is_whitespace());
    line.then(|| text.find('\n').unwrap_or(text.len()))
}

/// The quoted value after the first `key` that a `separator` follows: `dialect: "postgresql"`.
fn quoted_after<'t>(text: &'t str, key: &str, separator: char) -> Option<&'t str> {
    let value = after(text, key, separator)?;
    let quote = value
        .chars()
        .next()
        .filter(|first| matches!(first, '"' | '\'' | '`'))?;
    value[1..].split(quote).next()
}

/// The unquoted word after the first `key` that a `separator` follows: `adapter: postgresql`.
fn bare_after<'t>(text: &'t str, key: &str, separator: char) -> Option<&'t str> {
    let value = after(text, key, separator)?;
    let value = value.trim_matches(|c| matches!(c, '"' | '\''));
    let end = value
        .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .unwrap_or(value.len());
    Some(&value[..end]).filter(|word| !word.is_empty())
}

/// The text after the separator of the first `key` that stands as a whole word, in any line.
fn after<'t>(text: &'t str, key: &str, separator: char) -> Option<&'t str> {
    text.match_indices(key).find_map(|(at, _)| {
        let word = |c: char| c.is_ascii_alphanumeric() || c == '_';
        if text[..at].chars().next_back().is_some_and(word) {
            return None;
        }
        let rest = text[at + key.len()..].trim_start_matches(['"', '\'']);
        let rest = rest.trim_start_matches([' ', '\t']);
        rest.strip_prefix(separator)
            .map(|value| value.trim_start_matches([' ', '\t']))
    })
}

#[cfg(test)]
#[path = "dialect_tests.rs"]
mod tests;
