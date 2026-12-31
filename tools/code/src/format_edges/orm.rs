//! The SQL tables that an ORM schema declares, as references of the migration's table: a Drizzle
//! `pgTable("name", …)` call, and a Prisma `model` under its `@@map`. The ORM's own tool owns the
//! set of tables a schema declares but prints no position, so Code Belt reads each declaration's place
//! from the source (the hand-built part that `architecture.json` records) and asks the tool only
//! when no place names the table: a table the tool declares and no place writes, such as one built
//! through `pgTableCreator` or a many-to-many relation, is a gap of the answer, never a yes.

use std::ops::Range;
use std::path::Path;

use code_contract::{EvidenceSource, FileTarget, FormatReference, Gap, Origin, Provider, WorkspacePath};

use crate::Ending;
use crate::provider::orm::{self, Orm, Tables};
use crate::shown::Text;
use crate::syntax::embedded;

mod prisma;

const TABLE_FUNCTIONS: [&str; 3] = ["pgTable", "sqliteTable", "mysqlTable"];

/// The table that a deletion question is about, as it is spelled in the dialect's own rules.
pub(super) struct Wanted {
    pub(super) name: String,
    /// Only PostgreSQL tells `"People"` from `people`.
    pub(super) exact: bool,
}

impl Wanted {
    /// Whether a table of this name, in this schema, is the wanted one: a table of the schema
    /// `public` is the table without a schema.
    fn names(&self, name: &str, schema: Option<&str>) -> bool {
        let qualified = match schema {
            Some(schema) if schema != "public" => format!("{schema}.{name}"),
            _ => name.to_owned(),
        };
        let wanted = self.name.strip_prefix("public.").unwrap_or(&self.name);
        if self.exact {
            qualified == wanted
        } else {
            qualified.eq_ignore_ascii_case(wanted)
        }
    }
}

/// The ORM declarations of the wanted table: each is a reference, and its place is no gap of the
/// file that holds it. A declaration that no place writes is a gap.
#[derive(Default)]
pub(super) struct Declared {
    pub(super) references: Vec<FormatReference>,
    pub(super) gaps: Vec<Gap>,
    sites: Vec<(WorkspacePath, Range<usize>)>,
}

impl Declared {
    /// Whether the place of a file is, or holds, a declaration that is a reference.
    pub(super) fn holds(&self, file: &WorkspacePath, place: &Range<usize>) -> bool {
        self.sites
            .iter()
            .any(|(at, site)| at == file && place.start <= site.start && site.end <= place.end)
    }
}

/// A table that a file declares, and where its name is written.
struct Site {
    name: String,
    schema: Option<String>,
    at: Range<usize>,
    origin: Origin,
}

/// The ORM references and gaps of a deletion question about a table; none for any other target.
pub(super) fn declared(
    root: &Path,
    target: &FileTarget,
    wanted: &Wanted,
    files: &[(WorkspacePath, String)],
    stop: &dyn Fn() -> bool,
) -> Result<Declared, Ending> {
    let mut found = Declared::default();
    if !matches!(target, FileTarget::SqlTable { .. }) {
        return Ok(found);
    }
    for (file, text) in files {
        Ending::check_stop(stop)?;
        found.add_declared(file, text, wanted, target);
    }
    if found.sites.is_empty() {
        found.gaps = unwritten(root, wanted, files, stop)?;
    }
    Ok(found)
}

impl Declared {
    fn add_declared(&mut self, file: &WorkspacePath, text: &str, wanted: &Wanted, target: &FileTarget) {
        for site in sites(file, text, wanted) {
            self.add(file, text, &site, target);
        }
    }

    fn add(&mut self, file: &WorkspacePath, text: &str, site: &Site, target: &FileTarget) {
        match Text::new(file, text).span(site.at.start, site.at.end) {
            Ok(from) => {
                self.references
                    .push(FormatReference { from, to: target.clone(), origin: site.origin.clone() });
                self.sites.push((file.clone(), site.at.clone()));
            }
            Err(reason) => self.gaps.push(gap(file, reason)),
        }
    }
}

/// Whether the file is a snapshot that Drizzle's migrator writes beside its journal
/// (`meta/0000_snapshot.json`): the schema as of one migration, which the tool regenerates, so it
/// is migration history and no consumer of a table.
pub(super) fn is_snapshot(file: &WorkspacePath, files: &[(WorkspacePath, String)]) -> bool {
    let path = Path::new(file.as_str());
    let numbered = path
        .file_name()
        .and_then(|name| name.to_str())
        .and_then(|name| name.strip_suffix("_snapshot.json"))
        .is_some_and(|number| !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit()));
    let journal = path.parent().map(|folder| folder.join("_journal.json"));
    numbered
        && journal.is_some_and(|journal| {
            files
                .iter()
                .any(|(other, _)| Path::new(other.as_str()) == journal)
        })
}

/// The places of a file that write the table: for a Prisma schema its models, for a script the
/// string literal that Drizzle's table function takes as its first argument.
fn sites(file: &WorkspacePath, text: &str, wanted: &Wanted) -> Vec<Site> {
    if Orm::of(Path::new(file.as_str())) == Some(Orm::Prisma) {
        return prisma::tables(text)
            .into_iter()
            .map(|table| Site { name: table.name, schema: table.schema, at: table.at, origin: prisma_origin() })
            .filter(|site| wanted.names(&site.name, site.schema.as_deref()))
            .collect();
    }
    embedded::naming(file.as_str(), text, &wanted.name)
        .unwrap_or_default()
        .into_iter()
        .filter(|at| table_call_opens(text, at.start))
        .filter_map(|at| {
            let name = text.get(at.clone())?.trim_matches(['"', '\'', '`']);
            Some(Site { name: name.to_owned(), schema: None, at, origin: drizzle_origin() })
        })
        .filter(|site| wanted.names(&site.name, None))
        .collect()
}

/// Whether the literal that starts at `at` is the first argument of a call of Drizzle's `pgTable`,
/// `sqliteTable` or `mysqlTable` (imported by name or through a namespace). A call it does not
/// recognise leaves the table to the ORM tool's list of names.
fn table_call_opens(text: &str, at: usize) -> bool {
    // A template's text starts after its backtick.
    let before = text.get(..at).unwrap_or_default().trim_end();
    let before = before.strip_suffix('`').unwrap_or(before);
    TABLE_FUNCTIONS.iter().any(|function| {
        before
            .strip_suffix('(')
            .and_then(|call| call.strip_suffix(function))
            .is_some_and(|rest| !rest.ends_with(|c: char| c.is_alphanumeric() || matches!(c, '_' | '$')))
    })
}

/// The string literal is oxc's; that a table call opens it is Code Belt's reading of the text before it.
fn drizzle_origin() -> Origin {
    Origin { source: EvidenceSource::Syntax, program: crate::syntax::origin().program }
}

/// Code Belt's own reading of the lines of a Prisma schema.
fn prisma_origin() -> Origin {
    Origin {
        source: EvidenceSource::Syntax,
        program: Provider { name: "code-belt".to_owned(), version: env!("CARGO_PKG_VERSION").to_owned() },
    }
}

/// A gap for each ORM schema whose own tool declares the wanted table, or cannot say whether it
/// does, when no source declares it at a place.
fn unwritten(
    root: &Path,
    wanted: &Wanted,
    files: &[(WorkspacePath, String)],
    stop: &dyn Fn() -> bool,
) -> Result<Vec<Gap>, Ending> {
    let mut gaps = Vec::new();
    for (file, orm) in files
        .iter()
        .filter_map(|(file, text)| Some((file, runnable(file, text)?)))
    {
        Ending::check_stop(stop)?;
        let reason = match orm::tables(root, orm, file, stop)? {
            Tables::Read { program, names } => names
                .iter()
                .find(|name| wanted.names(name, None))
                .map(|name| {
                    format!("{program} declares the table {name} in this schema, and Code Belt finds no place that writes it")
                }),
            Tables::Unavailable(reason) => Some(format!("{reason}; this schema may declare the table")),
        };
        gaps.extend(reason.map(|reason| gap(file, reason)));
    }
    Ok(gaps)
}

/// The ORM whose tool can print the tables of this file: a Drizzle configuration, or the Prisma
/// schema that holds the datasource.
fn runnable(file: &WorkspacePath, text: &str) -> Option<Orm> {
    Orm::of(Path::new(file.as_str())).filter(|orm| *orm == Orm::Drizzle || text.contains("datasource"))
}

fn gap(file: &WorkspacePath, reason: String) -> Gap {
    crate::answer::no_verdict(file.clone(), Vec::new(), reason)
}

#[cfg(test)]
mod tests {
    use super::{Wanted, sites};
    use code_contract::WorkspacePath;

    fn written(file: &str, text: &str, name: &str) -> Vec<String> {
        let wanted = Wanted { name: name.to_owned(), exact: true };
        sites(&WorkspacePath::parse(file).expect("a path"), text, &wanted)
            .into_iter()
            .map(|site| text[site.at].to_owned())
            .collect()
    }

    #[test]
    fn a_table_function_whose_first_argument_is_the_name_writes_the_table_at_its_literal() {
        let text = "export const teams = pgTable(\"teams\", { id: serial() });\nconst a = sqliteTable(\n  'a_b', {});\nconst c = pg.mysqlTable(`c`, {});\nconst d = db.pgTable(\"d\");\n";
        for (name, literal) in [
            ("teams", "\"teams\""),
            ("a_b", "'a_b'"),
            ("c", "c"),
            ("d", "\"d\""),
        ] {
            assert_eq!(written("schema.ts", text, name), [literal], "{name}");
        }
    }

    #[test]
    fn a_table_that_a_creator_a_variable_or_another_call_names_has_no_place() {
        let text = "const table = pgTableCreator((n) => `app_${n}`);\nconst b = table(\"posts\", {});\nconst c = pgTableWithRls(\"y\", {});\nconst d = mypgTable(\"z\", {});\nconst e = other(\"pgTable(\", \"w\");\nconst f = pgTable(\"v\" + n);\n";
        for name in ["posts", "y", "z", "w"] {
            assert_eq!(
                written("schema.ts", text, name),
                Vec::<String>::new(),
                "{name}"
            );
        }
    }

    #[test]
    fn a_name_compares_by_the_case_of_its_dialect_and_a_file_that_is_not_a_script_has_no_place() {
        let text = "const t = pgTable(\"Chat\", {});\n";
        assert_eq!(written("schema.ts", text, "Chat"), ["\"Chat\""]);
        assert_eq!(written("schema.ts", text, "chat"), Vec::<String>::new());
        let loose = Wanted { name: "chat".to_owned(), exact: false };
        let file = WorkspacePath::parse("schema.ts").expect("a path");
        assert_eq!(sites(&file, text, &loose).len(), 1);
        assert_eq!(written("schema.py", text, "Chat"), Vec::<String>::new());
    }
}
