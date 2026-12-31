//! The application files that may use a SQL table which Code Belt does not match to its migration: a
//! string that names it in a script, a Prisma model that nothing reads, SQL in another language.
//! Each is a gap of an answer about the table, so a table that only application code uses is never
//! a yes. The match is the table's name as a whole word, never its meaning. An ORM table call
//! (`pgTable("name")`) and a Prisma model are not gaps: `orm` reads them as references.

use std::ops::Range;
use std::path::Path;

use code_contract::{FileTarget, FormatReference, Gap, WorkspacePath};

use crate::shown::Text;
use crate::syntax::embedded::{self, literals};
use crate::syntax::formats::SqlDialect;
use crate::{Ending, workspace};

use super::orm::{self, Declared, Wanted};

/// What application files say of the SQL table that a target names, or of the table of its column:
/// a reference for each ORM declaration of the table, and a gap for each file that may use it
/// where Code Belt does not match the use. Other targets have neither.
pub(super) struct Consumers {
    pub(super) references: Vec<FormatReference>,
    pub(super) gaps: Vec<Gap>,
}

pub(super) fn consumers(root: &Path, target: &FileTarget, stop: &dyn Fn() -> bool) -> Result<Consumers, Ending> {
    let Some(wanted) = table_of(target).map(|name| searched(root, target, name)) else {
        return Ok(Consumers { references: Vec::new(), gaps: Vec::new() });
    };
    let (scripts, mut gaps) = workspace::sources(root, None)?;
    let (schemas, schema_gaps) = workspace::source_texts(root, None, |path| written_plain(path).then_some(()), None)?;
    gaps.extend(schema_gaps);
    let files: Vec<_> = scripts
        .into_iter()
        .map(|(file, (_, text))| (file, text))
        .chain(schemas.into_iter().map(|(file, ((), text))| (file, text)))
        .collect();
    let declared = orm::declared(root, target, &wanted, &files, stop)?;
    for (file, text) in files
        .iter()
        .filter(|(file, _)| !orm::is_snapshot(file, &files))
    {
        Ending::check_stop(stop)?;
        gaps.extend(consumer(file, text, &wanted.name, &declared));
    }
    gaps.extend(declared.gaps);
    Ok(Consumers { references: declared.references, gaps })
}

/// The name to look for. Only PostgreSQL tells `"People"` from `people`; any other dialect, or none
/// declared, reads them as one table, so the name is compared without its case.
fn searched(root: &Path, target: &FileTarget, name: String) -> Wanted {
    let (FileTarget::SqlTable { file, .. } | FileTarget::SqlColumn { file, .. }) = target else {
        return Wanted { name, exact: true };
    };
    match workspace::project_sql_dialect(root, file) {
        Some(SqlDialect::Postgres) => Wanted { name, exact: true },
        _ => Wanted { name: name.to_ascii_lowercase(), exact: false },
    }
}

/// The unqualified, unquoted name of the table that the target is or belongs to.
pub(super) fn table_of(target: &FileTarget) -> Option<String> {
    let (FileTarget::SqlTable { name, .. } | FileTarget::SqlColumn { table: name, .. }) = target else {
        return None;
    };
    let last = name.rsplit('.').next().unwrap_or(name);
    Some(last.trim_matches('"').to_owned()).filter(|name| !name.is_empty())
}

/// Whether the line writes the name alone between quotes, as an ORM table setting does.
fn quoted(line: &str, name: &str) -> bool {
    ['"', '\'', '`']
        .iter()
        .any(|quote| line.contains(&format!("{quote}{name}{quote}")))
}

/// Whether the file is a Prisma schema, or a configuration or data file, that writes a table name
/// with no quotes (`name: people`), so that any whole word of it may be the table. A package
/// manifest, a lock file and a compiler setting name no table.
fn written_plain(path: &Path) -> bool {
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default();
    let plain = path.extension().and_then(|extension| extension.to_str());
    matches!(plain, Some("prisma" | "yml" | "yaml" | "toml" | "json"))
        && !name.contains("lock")
        && !name.starts_with("package")
        && !name.starts_with("tsconfig")
}

fn consumer(file: &WorkspacePath, text: &str, name: &str, declared: &Declared) -> Option<Gap> {
    if !literals::holds_word(text, name) {
        return None;
    }
    let mut places = naming_places(file, text, name);
    places.retain(|place| !declared.holds(file, place));
    let lines = Text::new(file, text);
    if places.is_empty() {
        return None;
    }
    Some(crate::answer::no_verdict(
        file.clone(),
        places
            .iter()
            .filter_map(|place| lines.position(place.start).ok())
            .collect(),
        format!(
            "this file holds a string, SQL or ORM schema that names {name}, and Code Belt does not match application SQL or ORM tables to their migrations"
        ),
    ))
}

/// Where the text names the table: the string literals of a script, else the lines of another
/// language that write it as a SQL or ORM name. A Prisma schema or a configuration file names it by any whole word, since
/// its models, `@@map` settings and keys carry no quotes.
fn naming_places(file: &WorkspacePath, text: &str, name: &str) -> Vec<Range<usize>> {
    embedded::naming(file.as_str(), text, name).unwrap_or_else(|| {
        let schema = written_plain(Path::new(file.as_str()));
        let mut start = 0;
        text.split_inclusive('\n')
            .map(|line| {
                let at = start..start + line.len();
                start = at.end;
                (at, line)
            })
            .filter(|(_, line)| {
                if schema {
                    literals::holds_word(line, name)
                } else {
                    line.contains(['"', '\'', '`']) && (literals::names_table(line, name) || quoted(line, name))
                }
            })
            .map(|(at, _)| at)
            .collect()
    })
}
