//! Rust crate roots, the workspace crates they depend on and the external names of each target.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use code_contract::WorkspacePath;

use super::cargo::{Package, relative};

pub(super) struct Library {
    pub(super) name: String,
    pub(super) file: WorkspacePath,
}

pub(super) type CrateRoots = BTreeMap<PathBuf, Library>;

pub(super) fn libraries(root: &Path, packages: &[Package]) -> CrateRoots {
    packages
        .iter()
        .filter_map(|package| {
            let directory = package.manifest_path.parent()?.to_path_buf();
            let target = package.targets.iter().find(|target| target.library())?;
            let file = relative(root, &target.src_path)?;
            let name = target.name.replace('-', "_");
            Some((directory, Library { name, file }))
        })
        .collect()
}

pub(super) fn external_crates(
    package: &Package,
    libraries: &CrateRoots,
    target: &WorkspacePath,
) -> BTreeMap<String, Option<WorkspacePath>> {
    let mut externs: BTreeMap<_, _> = ["std", "core", "alloc", "proc_macro"]
        .into_iter()
        .map(|name| (name.to_owned(), None))
        .collect();
    externs.extend(package.dependencies.iter().map(|dependency| {
        let library = dependency
            .path
            .as_ref()
            .and_then(|directory| libraries.get(directory));
        let actual = library.map_or(dependency.name.as_str(), |library| library.name.as_str());
        let alias = dependency
            .rename
            .as_deref()
            .unwrap_or(actual)
            .replace('-', "_");
        (alias, library.map(|library| library.file.clone()))
    }));
    if let Some(library) = package
        .manifest_path
        .parent()
        .and_then(|directory| libraries.get(directory))
        && &library.file != target
    {
        externs.insert(library.name.clone(), Some(library.file.clone()));
    }
    externs
}
