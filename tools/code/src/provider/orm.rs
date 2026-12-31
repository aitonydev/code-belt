//! The tables an ORM schema declares, asked of the project's own ORM tool: it owns what a schema
//! means at its installed version. `drizzle-kit export --sql` and `prisma migrate diff
//! --from-empty --to-schema-datamodel --script` print the schema's DDL without a database, and
//! Code Belt's admitted Node runs the tool's own entry point in the folder of the schema's file. Running
//! it runs the project's schema, which is the trust that `astro check` and the Tailwind scan take.
//! The tools print names, never the position of a declaration.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

use code_contract::{LanguageName, WorkspacePath};
use serde::Deserialize;

use crate::Ending;
use crate::graph::process;
use crate::session::NoAnswer;
use crate::syntax::formats::{Format, Kind, SqlDialect};
use crate::workspace;

/// The Prisma major whose `migrate diff` flags Code Belt has run. Prisma 7 renames them.
const PRISMA_MAJOR: &str = "6";

/// An ORM whose own tool renders the DDL of its schema.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Orm {
    Drizzle,
    Prisma,
}

impl Orm {
    /// The ORM whose schema or configuration the file is: `drizzle.config.*` or a `.prisma` file.
    pub(crate) fn of(file: &Path) -> Option<Self> {
        let name = file.file_name()?.to_str()?;
        if name.starts_with("drizzle.config.") {
            return Some(Self::Drizzle);
        }
        (file.extension()? == "prisma").then_some(Self::Prisma)
    }

    const fn package(self) -> &'static str {
        match self {
            Self::Drizzle => "drizzle-kit",
            Self::Prisma => "prisma",
        }
    }
}

/// What the project's tool printed.
pub(crate) enum Tables {
    /// The tables of the schema, as the program (`drizzle-kit 0.31.11`) declares them.
    Read { program: String, names: Vec<String> },
    /// The tool could not say, for a reason a person can act on.
    Unavailable(String),
}

enum Stopped {
    Ended(Ending),
    Unavailable(String),
}

impl From<String> for Stopped {
    fn from(reason: String) -> Self {
        Self::Unavailable(reason)
    }
}

/// The tables that the ORM tool of `file` (its configuration or schema) declares. A question that
/// was stopped is an `Ending`; anything else that stops the tool from answering is `Unavailable`.
pub(crate) fn tables(root: &Path, orm: Orm, file: &WorkspacePath, stop: &dyn Fn() -> bool) -> Result<Tables, Ending> {
    match read(root, orm, file, stop) {
        Ok((program, names)) => Ok(Tables::Read { program, names }),
        Err(Stopped::Unavailable(reason)) => Ok(Tables::Unavailable(reason)),
        Err(Stopped::Ended(ending)) => Err(ending),
    }
}

fn read(root: &Path, orm: Orm, file: &WorkspacePath, stop: &dyn Fn() -> bool) -> Result<(String, Vec<String>), Stopped> {
    let dialect = workspace::project_sql_dialect(root, file).ok_or_else(|| {
        format!("{file} declares no SQL dialect that Code Belt reads, so the tables of its schema cannot be read")
    })?;
    let folder = Path::new(file.as_str())
        .parent()
        .unwrap_or_else(|| Path::new(""));
    let tool = installed(root, folder, orm.package())?;
    let name = Path::new(file.as_str()).file_name().unwrap_or_default();
    let node = super::tailwind::node_program()?;
    let args = arguments(orm, &tool, name)?;
    let environment = BTreeMap::from([
        (
            OsString::from("PATH"),
            std::env::var_os("PATH").unwrap_or_default(),
        ),
        // Prisma asks its own servers for updates unless told not to.
        (OsString::from("CHECKPOINT_DISABLE"), OsString::from("1")),
        (
            OsString::from("PRISMA_HIDE_UPDATE_MESSAGE"),
            OsString::from("1"),
        ),
    ]);
    let cwd = root.join(folder);
    let program = format!("{} {}", orm.package(), tool.version);
    let exit = process::exit(&node, args, &cwd, environment, stop).map_err(|no_answer| match no_answer {
        NoAnswer::Stopped => Stopped::Ended(Ending::Cancelled),
        NoAnswer::Failed(_, detail) => Stopped::Unavailable(format!("{program} did not run: {detail}")),
    })?;
    if !exit.success {
        let stderr = String::from_utf8_lossy(&exit.stderr);
        let stderr = ait_core::redact::redact(&stderr);
        return Err(format!("{program} failed: {}", stderr.text().trim()).into());
    }
    let ddl = String::from_utf8(exit.stdout).map_err(|_| format!("{program} printed no text"))?;
    let names = table_names(&ddl, dialect).ok_or_else(|| format!("Code Belt could not read the SQL that {program} printed"))?;
    Ok((program, names))
}

/// The tables that a script of DDL creates.
fn table_names(ddl: &str, dialect: SqlDialect) -> Option<Vec<String>> {
    let document = Format::from_language(LanguageName::Sql)?
        .parse_in(ddl, Some(dialect))
        .ok()?;
    Some(
        document
            .items
            .into_iter()
            .filter(|item| item.kind == Kind::Table)
            .map(|item| item.name)
            .collect(),
    )
}

/// The entry point and the version of a package that `node_modules` of the schema's folder or of an
/// outer folder holds.
struct Installed {
    entry: PathBuf,
    version: String,
}

#[derive(Deserialize)]
struct Manifest {
    version: String,
    bin: Bin,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Bin {
    Entry(String),
    Named(BTreeMap<String, String>),
}

fn installed(root: &Path, folder: &Path, package: &str) -> Result<Installed, String> {
    let (manifest, directory) = folder
        .ancestors()
        .map(|outer| root.join(outer).join("node_modules").join(package))
        .find_map(|directory| {
            Some((
                std::fs::read(directory.join("package.json")).ok()?,
                directory,
            ))
        })
        .ok_or_else(|| format!("{package} is not installed in node_modules, so its schema's tables cannot be read"))?;
    let manifest: Manifest =
        serde_json::from_slice(&manifest).map_err(|error| format!("the package.json of {package} is not readable: {error}"))?;
    let entry = match manifest.bin {
        Bin::Entry(entry) => Some(entry),
        Bin::Named(mut entries) => entries.remove(package),
    }
    .ok_or_else(|| format!("{package} declares no command named {package}"))?;
    Ok(Installed { entry: directory.join(entry), version: manifest.version })
}

fn arguments(orm: Orm, tool: &Installed, name: &std::ffi::OsStr) -> Result<Vec<OsString>, String> {
    let mut args = vec![tool.entry.clone().into_os_string()];
    match orm {
        Orm::Drizzle => args.extend(
            ["export", "--config"]
                .map(OsString::from)
                .into_iter()
                .chain([name.to_owned(), "--sql".into()]),
        ),
        Orm::Prisma => {
            if tool.version.split('.').next() != Some(PRISMA_MAJOR) {
                return Err(format!(
                    "Code Belt has run Prisma {PRISMA_MAJOR} only, and this project has prisma {}",
                    tool.version
                ));
            }
            args.extend(["migrate", "diff", "--from-empty", "--to-schema-datamodel"].map(OsString::from));
            args.extend([name.to_owned(), "--script".into()]);
        }
    }
    Ok(args)
}
