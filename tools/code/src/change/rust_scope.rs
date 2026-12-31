//! The packages that a change of Rust files can break: each workspace member that holds a touched
//! file, or names one by a path out of its own folder, and each member that depends on one of those,
//! directly or through other packages. Every member is one of them when a file can change the
//! build of all, or belongs to none.

use std::collections::BTreeSet;
use std::path::Path;

use code_contract::WorkspacePath;

use crate::Ending;
use crate::graph::{Compiled, cargo_compiled};
use crate::session::NoAnswer;
use crate::workspace;

/// The package flags of `cargo check` over a change of the `touched` files of the workspace at
/// `root`. There are none where the command without them reads the same packages, and where
/// Cargo cannot say what the workspace holds.
pub(super) fn flags(root: &Path, touched: &BTreeSet<WorkspacePath>, stop: &dyn Fn() -> bool) -> Result<Vec<String>, Ending> {
    let Ok(folder) = crate::provider::cargo_folder(root) else {
        return Ok(Vec::new());
    };
    let packages = match cargo_compiled(root, &folder.join("Cargo.toml"), stop) {
        Ok(packages) => packages,
        Err(NoAnswer::Stopped) => return Err(Ending::Cancelled),
        Err(NoAnswer::Failed(..)) => return Ok(Vec::new()),
    };
    Ok(selection(
        &packages,
        affected(root, &folder, &packages, touched).as_ref(),
    ))
}

/// The names of the members that the change can break, or `None` for all of them.
fn affected<'p>(
    root: &Path,
    folder: &Path,
    packages: &'p [Compiled],
    touched: &BTreeSet<WorkspacePath>,
) -> Option<BTreeSet<&'p str>> {
    if touched.iter().any(changes_every_build) || replaces_by_path(&folder.join("Cargo.toml")) {
        return None;
    }
    let mut seeds = BTreeSet::new();
    for file in touched {
        let holder = holder(packages, &root.join(file.as_str())).filter(|package| package.member)?;
        seeds.insert(holder.name.as_str());
    }
    seeds.extend(reaching(root, packages, touched)?);
    Some(dependents(packages, seeds))
}

/// Whether `file` is a manifest, a lock file, a toolchain file or a configuration of Cargo.
fn changes_every_build(file: &WorkspacePath) -> bool {
    let path = Path::new(file.as_str());
    let name = path.file_name().and_then(std::ffi::OsStr::to_str);
    matches!(
        name,
        Some("Cargo.toml" | "Cargo.lock" | "rust-toolchain" | "rust-toolchain.toml")
    ) || path.components().any(|part| part.as_os_str() == ".cargo")
}

/// Whether the workspace replaces a package by a folder, which the declared dependencies of a
/// registry crate do not show. A manifest that cannot be read may do so.
fn replaces_by_path(manifest: &Path) -> bool {
    let Some(document) = std::fs::read_to_string(manifest)
        .ok()
        .and_then(|text| text.parse::<toml_edit::DocumentMut>().ok())
    else {
        return true;
    };
    ["patch", "replace"]
        .iter()
        .filter_map(|key| document.get(key))
        .any(names_a_path)
}

fn names_a_path(item: &toml_edit::Item) -> bool {
    item.as_table_like()
        .is_some_and(|table| table.contains_key("path") || table.iter().any(|(_, inner)| names_a_path(inner)))
}

/// The package whose folder is the nearest above `file`.
fn holder<'p>(packages: &'p [Compiled], file: &Path) -> Option<&'p Compiled> {
    packages
        .iter()
        .flat_map(|package| package.folders.iter().map(move |folder| (folder, package)))
        .filter(|(folder, _)| file.starts_with(folder))
        .max_by_key(|(folder, _)| folder.components().count())
        .map(|(_, package)| package)
}

/// The members whose Rust files spell a path that ends in the name of a touched file, as a
/// `#[path]` or an `include!` of another package's file does. A name that only looks alike adds a
/// package to the check. `None` when the files cannot be read.
fn reaching<'p>(root: &Path, packages: &'p [Compiled], touched: &BTreeSet<WorkspacePath>) -> Option<BTreeSet<&'p str>> {
    let spelled: Vec<String> = touched
        .iter()
        .filter_map(|file| {
            Some(format!(
                "/{}\"",
                Path::new(file.as_str()).file_name()?.to_str()?
            ))
        })
        .collect();
    let rust = |path: &Path| path.extension().is_some_and(|extension| extension == "rs");
    let (texts, _) = workspace::texts_of(root, None, rust).ok()?;
    let naming = texts
        .iter()
        .filter(|(_, text)| spelled.iter().any(|name| text.contains(name.as_str())));
    Some(
        naming
            .filter_map(|(file, _)| holder(packages, &root.join(file.as_str())))
            .filter(|package| package.member)
            .map(|package| package.name.as_str())
            .collect(),
    )
}

/// The members among `seeds` and the packages that depend on them, through any package.
fn dependents<'p>(packages: &'p [Compiled], seeds: BTreeSet<&'p str>) -> BTreeSet<&'p str> {
    let mut reached = seeds;
    loop {
        let more: Vec<&str> = packages
            .iter()
            .filter(|package| !reached.contains(package.name.as_str()))
            .filter(|package| {
                package
                    .dependencies
                    .iter()
                    .any(|name| reached.contains(name.as_str()))
            })
            .map(|package| package.name.as_str())
            .collect();
        if more.is_empty() {
            break;
        }
        reached.extend(more);
    }
    reached.retain(|name| {
        packages
            .iter()
            .any(|package| package.member && package.name == *name)
    });
    reached
}

/// The flags that select `affected`, or every member when it is `None`. A command without any
/// reads the default members.
fn selection(packages: &[Compiled], affected: Option<&BTreeSet<&str>>) -> Vec<String> {
    let members = || packages.iter().filter(|package| package.member);
    let chosen: Vec<&Compiled> = members()
        .filter(|package| affected.is_none_or(|names| names.contains(package.name.as_str())))
        .collect();
    if chosen.iter().map(|package| &package.name).eq(members()
        .filter(|package| package.default)
        .map(|package| &package.name))
    {
        return Vec::new();
    }
    if chosen.len() == members().count() {
        return vec!["--workspace".to_owned()];
    }
    chosen
        .into_iter()
        .flat_map(|package| {
            [
                "-p".to_owned(),
                format!("{}@{}", package.name, package.version),
            ]
        })
        .collect()
}

#[cfg(test)]
#[path = "../../tests/process/internal/rust_scope.rs"]
mod process;
