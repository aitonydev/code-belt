//! Cargo identifies the workspace crate roots and the renamed path dependencies. Cargo runs
//! offline, locked and without dependency resolution, from the root of the file system, so that
//! no configuration of the examined workspace can supply the program or change its answer.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use code_contract::{EvidenceSource, Gap, Origin, Provider, WorkspacePath};
use serde::Deserialize;

use super::super::process;
use super::kept;
use super::metadata::metadata;
use crate::answer::closure;
use crate::question::Ending;
use crate::session::{self, NoAnswer};
use crate::workspace;

#[derive(Deserialize)]
pub(super) struct Package {
    pub name: String,
    pub version: String,
    pub manifest_path: PathBuf,
    pub targets: Vec<Target>,
    pub dependencies: Vec<Dependency>,
}

#[derive(Deserialize)]
pub(super) struct Target {
    pub name: String,
    pub kind: Vec<String>,
    pub src_path: PathBuf,
    pub edition: String,
    #[serde(default, rename = "required-features")]
    pub required_features: Vec<String>,
}

impl Target {
    pub(super) fn library(&self) -> bool {
        self.kind.iter().any(|kind| {
            matches!(
                kind.as_str(),
                "lib" | "proc-macro" | "rlib" | "dylib" | "cdylib" | "staticlib"
            )
        })
    }
}

#[derive(Deserialize)]
pub(super) struct Dependency {
    pub name: String,
    pub rename: Option<String>,
    pub path: Option<PathBuf>,
}

/// The `cargo` that this module asks, from the root of the file system.
pub(super) fn program() -> PathBuf {
    session::behind_the_shim("cargo", Path::new("/"))
}

fn origin(cargo: &Path) -> Result<Origin, Gap> {
    let program = named(cargo).ok_or_else(|| Gap::EvidenceSourceUnavailable {
        source: EvidenceSource::ModuleGraph,
        program: "cargo".to_owned(),
        install: "Install Cargo with the workspace's Rust toolchain.".to_owned(),
    })?;
    Ok(Origin { source: EvidenceSource::ModuleGraph, program })
}

/// Cargo as an answer names it.
pub(crate) fn provider() -> Option<Provider> {
    named(&program())
}

fn named(cargo: &Path) -> Option<Provider> {
    let printed = String::from_utf8(version_line(cargo)?).ok()?;
    let version = session::version_token(&printed)?;
    Some(Provider { name: "cargo".to_owned(), version })
}

/// What `cargo --version` prints, asked once for each copy of the program.
fn version_line(cargo: &Path) -> Option<Vec<u8>> {
    let asked = (cargo.to_path_buf(), None);
    if let Some(known) = kept::printed(&asked) {
        return Some(known);
    }
    let began = kept::now();
    let environment = std::env::vars_os().collect();
    let printed = process::run(
        cargo,
        vec!["--version".into()],
        Path::new("/"),
        environment,
        &|| false,
    )
    .ok()?;
    // A name that is no path is a program that the search path chooses, so its file is not known.
    if cargo.is_absolute() {
        kept::keep(asked, &printed, [cargo.to_path_buf()].into(), began);
    }
    Some(printed)
}

/// The packages of the manifests that own the Rust files, read by Cargo. A manifest that Cargo
/// cannot read is a gap of the files it owns; the others still answer.
#[derive(Default)]
pub(super) struct Projects {
    pub(super) packages: Vec<Package>,
    pub(super) read: workspace::Digests,
    pub(super) gaps: Vec<Gap>,
}

/// The packages, with the Cargo that named them. The version and the packages are asked together,
/// because each waits for a program to start.
pub(super) fn projects_with_origin<'a>(
    root: &Path,
    files: impl Iterator<Item = &'a WorkspacePath>,
    stop: &dyn Fn() -> bool,
) -> Result<(Result<Origin, Gap>, Projects), Ending> {
    let cargo = program();
    std::thread::scope(|scope| {
        let version = scope.spawn(|| origin(&cargo));
        let projects = projects_by(&cargo, root, files, stop)?;
        let origin = version
            .join()
            .unwrap_or_else(|panic| std::panic::resume_unwind(panic));
        Ok((origin, projects))
    })
}

pub(super) fn projects<'a>(
    root: &Path,
    files: impl Iterator<Item = &'a WorkspacePath>,
    stop: &dyn Fn() -> bool,
) -> Result<Projects, Ending> {
    projects_by(&program(), root, files, stop)
}

fn projects_by<'a>(
    cargo: &Path,
    root: &Path,
    files: impl Iterator<Item = &'a WorkspacePath>,
    stop: &dyn Fn() -> bool,
) -> Result<Projects, Ending> {
    let mut projects = Projects::default();
    let mut packages = Vec::new();
    for path in manifests(root, files) {
        match metadata(cargo, root, &path, stop) {
            Ok(project) => {
                remember(root, &path, &mut projects);
                packages.extend(project);
            }
            Err(NoAnswer::Stopped) => return Err(Ending::Cancelled),
            Err(NoAnswer::Failed(_, reason)) => {
                projects
                    .gaps
                    .extend(relative(root, &path).map(|file| crate::answer::no_verdict(file, Vec::new(), reason)));
            }
        }
    }
    packages.sort_by(|a, b| a.manifest_path.cmp(&b.manifest_path));
    packages.dedup_by(|a, b| a.manifest_path == b.manifest_path);
    for package in &packages {
        remember(root, &package.manifest_path, &mut projects);
    }
    projects.packages = packages;
    Ok(projects)
}

/// The root manifest when there is one; otherwise the nearest manifest above each Rust file.
fn manifests<'a>(root: &Path, files: impl Iterator<Item = &'a WorkspacePath>) -> BTreeSet<PathBuf> {
    let root_manifest = root.join("Cargo.toml");
    if root_manifest.is_file() {
        return [root_manifest].into();
    }
    files.filter_map(|file| manifest(root, file)).collect()
}

fn manifest(root: &Path, file: &WorkspacePath) -> Option<PathBuf> {
    let full = root.join(file.as_str());
    full.parent()?
        .ancestors()
        .take_while(|folder| folder.starts_with(root))
        .map(|folder| folder.join("Cargo.toml"))
        .find(|manifest| manifest.is_file())
}

fn remember(root: &Path, path: &Path, projects: &mut Projects) {
    let Some(file) = relative(root, path) else {
        return;
    };
    match workspace::text(root, &file) {
        Ok(text) => {
            projects.read.insert(file, blake3::hash(text.as_bytes()));
        }
        Err(reason) => projects.gaps.push(Gap::UnreadableFile { file, reason }),
    }
}

pub(super) fn relative(root: &Path, absolute: &Path) -> Option<WorkspacePath> {
    workspace::reported_path(absolute.strip_prefix(root).ok()?)
}

pub(super) fn inventory(
    root: &Path,
    packages: &[Package],
    origin: &Origin,
    gaps: &mut Vec<Gap>,
) -> BTreeMap<closure::Target, Origin> {
    let mut inventory = BTreeMap::new();
    let targets = packages.iter().flat_map(|package| {
        let manifest = relative(root, &package.manifest_path);
        manifest.into_iter().flat_map(move |manifest| {
            package
                .targets
                .iter()
                .map(move |target| (manifest.clone(), target))
        })
    });
    for (manifest, target) in targets {
        let Some(file) = relative(root, &target.src_path) else {
            gaps.push(crate::answer::no_verdict(
                manifest,
                Vec::new(),
                format!("Cargo target {} leads outside the workspace", target.name),
            ));
            continue;
        };
        inventory.insert(
            closure::Target {
                manifest,
                root: file,
                name: target.name.clone(),
                kinds: target.kind.clone(),
                edition: target.edition.clone(),
                required_features: target.required_features.clone(),
            },
            origin.clone(),
        );
    }
    inventory
}
