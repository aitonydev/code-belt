//! The packages that a check of a Cargo workspace compiles from folders of the project: its
//! members, and each package outside it that a path dependency leads to, with what each declares
//! that it depends on. Dev, build, optional and target dependencies are all declared.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use code_contract::WorkspacePath;

use super::cargo::{self, Package};
use super::metadata::{Member, Metadata, report};
use crate::provider::cargo_folder;
use crate::session::NoAnswer;

pub(crate) struct Compiled {
    pub(crate) name: String,
    pub(crate) version: String,
    /// The folder of its manifest, then that of each target that Cargo reads from outside it.
    pub(crate) folders: Vec<PathBuf>,
    /// The package names that it depends on.
    pub(crate) dependencies: BTreeSet<String>,
    pub(crate) member: bool,
    /// Whether a command of Cargo with no package selection reads it.
    pub(crate) default: bool,
}

/// Cargo is asked without dependency resolution, so it needs no crate that is not downloaded.
pub(crate) fn compiled(root: &Path, manifest: &Path, stop: &dyn Fn() -> bool) -> Result<Vec<Compiled>, NoAnswer> {
    let program = cargo::program();
    let mut found = Walk::members(report(&program, root, manifest, stop)?);
    while let Some(folder) = found.outside.pop() {
        if !found.holds(&folder) {
            found.add_at(
                &folder,
                report(&program, root, &folder.join("Cargo.toml"), stop)?,
            );
        }
    }
    Ok(found.packages)
}

/// The folder of the Cargo workspace that compiles `file`, below `root`, when it is not the one that
/// `root` is built from: a package such as `fuzz` that keeps a workspace of its own.
pub(crate) fn own_workspace(root: &Path, file: &WorkspacePath, stop: &dyn Fn() -> bool) -> Option<PathBuf> {
    let manifest = Path::new(file.as_str())
        .ancestors()
        .skip(1)
        .map(|folder| root.join(folder).join("Cargo.toml"))
        .find(|manifest| manifest.is_file())?;
    let asked = report(&cargo::program(), root, &manifest, stop).ok()?;
    let folder = asked.workspace_root;
    let is_apart = cargo_folder(root).is_ok_and(|built| built != folder);
    is_apart
        .then(|| folder.strip_prefix(root).ok().map(Path::to_path_buf))
        .flatten()
}

#[derive(Default)]
struct Walk {
    packages: Vec<Compiled>,
    /// The folders of the path dependencies that are still to be read.
    outside: Vec<PathBuf>,
}

impl Walk {
    fn members(workspace: Metadata) -> Self {
        let mut found = Self::default();
        for Member { id, package, .. } in workspace.packages {
            let default = workspace.workspace_default_members.contains(&id);
            found.add(package, workspace.workspace_members.contains(&id), default);
        }
        found
    }

    fn holds(&self, folder: &Path) -> bool {
        self.packages
            .iter()
            .any(|known| known.folders.first().is_some_and(|own| own == folder))
    }

    /// Adds the package of `folder`, which is no member, from what Cargo reports there.
    fn add_at(&mut self, folder: &Path, reported: Metadata) {
        for Member { package, .. } in reported.packages {
            if package.manifest_path.parent() == Some(folder) {
                self.add(package, false, false);
            }
        }
    }

    fn add(&mut self, package: Package, member: bool, default: bool) {
        let Some(folder) = package.manifest_path.parent() else {
            return;
        };
        let elsewhere = package
            .targets
            .iter()
            .filter(|target| !target.src_path.starts_with(folder))
            .filter_map(|target| target.src_path.parent().map(Path::to_path_buf));
        let folders = std::iter::once(folder.to_path_buf())
            .chain(elsewhere)
            .collect();
        self.outside.extend(
            package
                .dependencies
                .iter()
                .filter_map(|dependency| dependency.path.clone()),
        );
        let dependencies = package
            .dependencies
            .into_iter()
            .map(|dependency| dependency.name)
            .collect();
        self.packages
            .push(Compiled { name: package.name, version: package.version, folders, dependencies, member, default });
    }
}
