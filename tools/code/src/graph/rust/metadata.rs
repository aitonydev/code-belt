//! One bounded `cargo metadata` run for a manifest, and the packages that it reports. The child
//! runs offline, locked and without dependency resolution, from the root of the file system, so
//! that no configuration of the examined workspace can supply the program or change its answer.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::ffi::OsString;
use std::path::{Path, PathBuf};

use code_contract::{EvidenceSource, Gap, Origin, Provider, WorkspacePath};
use serde::Deserialize;

use super::cargo::{self, Package};
use super::kept;
use crate::answer::closure::Target;
use crate::graph::process;
use crate::provider::Language;
use crate::session::{FailureKind, NoAnswer};
use crate::workspace::Digests;

#[derive(Deserialize)]
pub(super) struct Metadata {
    pub(super) workspace_root: PathBuf,
    pub(super) workspace_members: BTreeSet<String>,
    /// The members that a command of Cargo with no package selection reads.
    #[serde(default)]
    pub(super) workspace_default_members: BTreeSet<String>,
    pub(super) packages: Vec<Member>,
    resolve: Option<Resolve>,
}

#[derive(Deserialize)]
pub(in crate::graph) struct Receipt {
    cargo_version: String,
    manifests: BTreeMap<WorkspacePath, String>,
    rust_files: BTreeSet<WorkspacePath>,
    metadata: Metadata,
}

#[derive(Deserialize)]
pub(super) struct Member {
    pub(super) id: String,
    features: BTreeMap<String, Vec<String>>,
    #[serde(flatten)]
    pub(super) package: Package,
}

#[derive(Deserialize)]
struct Resolve {
    root: Option<String>,
    nodes: Vec<Node>,
}

#[derive(Deserialize)]
struct Node {
    id: String,
    features: BTreeSet<String>,
    dependencies: Vec<String>,
}

pub(in crate::graph) struct ResolvedTargets {
    pub(in crate::graph) targets: BTreeMap<Target, BTreeSet<String>>,
    pub(in crate::graph) features: String,
    pub(in crate::graph) gaps: Vec<Gap>,
    members: BTreeMap<PathBuf, String>,
    reverse: BTreeMap<String, Vec<String>>,
}

impl ResolvedTargets {
    fn include(&mut self, root: &Path, directory: PathBuf, member: Member, enabled: &BTreeSet<String>, origin: &Origin) {
        let packages = std::slice::from_ref(&member.package);
        let catalogued = cargo::inventory(root, packages, origin, &mut self.gaps);
        self.targets.extend(
            catalogued
                .into_keys()
                .filter(|target| {
                    target
                        .required_features
                        .iter()
                        .all(|required| enabled.contains(required))
                })
                .map(|target| (target, enabled.clone())),
        );
        self.members.insert(directory, member.id);
    }

    pub(in crate::graph) fn candidate_files<'a>(
        &self,
        selected: &BTreeSet<WorkspacePath>,
        files: impl Iterator<Item = &'a WorkspacePath>,
    ) -> Vec<&'a WorkspacePath> {
        let package = |file: &WorkspacePath| {
            Path::new(file.as_str())
                .ancestors()
                .find_map(|folder| self.members.get(folder))
        };
        let Some(seeds) = selected.iter().map(package).collect::<Option<Vec<_>>>() else {
            return files.collect();
        };
        let mut included = BTreeSet::new();
        let mut pending: VecDeque<_> = seeds.into();
        while let Some(member) = pending.pop_front() {
            if included.insert(member) {
                pending.extend(self.reverse.get(member).into_iter().flatten());
            }
        }
        files
            .filter(|file| package(file).is_none_or(|member| included.contains(member)))
            .collect()
    }
}

impl Receipt {
    pub(in crate::graph) fn targets(self, root: &Path, observed: &Digests) -> Result<ResolvedTargets, String> {
        if self.metadata.workspace_root != root || !self.matches(observed) {
            return Err("the Cargo inventory does not match this workspace's manifests and Rust file inventory".to_owned());
        }
        let Resolve { root: primary, nodes } = self
            .metadata
            .resolve
            .ok_or("the Cargo inventory has no dependency resolution")?;
        let reverse = reverse_dependencies(&nodes);
        let active: BTreeMap<_, _> = nodes
            .iter()
            .map(|node| (&node.id, &node.features))
            .collect();
        let primary = primary.as_ref().and_then(|id| {
            self.metadata
                .packages
                .iter()
                .find(|member| &member.id == id)
        });
        let features = configuration(primary.and_then(|member| {
            active
                .get(&member.id)
                .copied()
                .map(|active| (member, active))
        }));
        let origin = Origin {
            source: EvidenceSource::ModuleGraph,
            program: Provider { name: "cargo".to_owned(), version: self.cargo_version },
        };
        let mut resolved =
            ResolvedTargets { targets: BTreeMap::new(), features, gaps: Vec::new(), members: BTreeMap::new(), reverse };
        for (directory, member) in members(
            root,
            self.metadata.packages,
            self.metadata.workspace_members,
        )? {
            let enabled = active
                .get(&member.id)
                .copied()
                .ok_or_else(|| format!("Cargo did not resolve workspace member {}", member.id))?;
            resolved.include(root, directory, member, enabled, &origin);
        }
        Ok(resolved)
    }

    fn matches(&self, observed: &Digests) -> bool {
        let files = observed
            .keys()
            .filter(|file| Language::of(Path::new(file.as_str())) == Some(Language::Rust));
        let manifests = observed.iter().filter(|(file, _)| manifest_input(file));
        files.eq(self.rust_files.iter())
            && manifests.map(|(file, hash)| (file, *hash)).eq(self
                .manifests
                .iter()
                .map(|(file, content)| (file, blake3::hash(content.as_bytes()))))
    }
}

fn members(root: &Path, packages: Vec<Member>, mut expected: BTreeSet<String>) -> Result<Vec<(PathBuf, Member)>, String> {
    let admitted = packages
        .into_iter()
        .filter(|member| expected.remove(&member.id))
        .map(|member| {
            let directory = member
                .package
                .manifest_path
                .strip_prefix(root)
                .ok()
                .and_then(Path::parent)
                .ok_or_else(|| {
                    format!(
                        "Cargo workspace member {} leads outside admission",
                        member.id
                    )
                })?;
            Ok((directory.to_path_buf(), member))
        })
        .collect::<Result<Vec<_>, String>>()?;
    if let Some(missing) = expected.first() {
        return Err(format!(
            "the Cargo inventory omitted workspace member {missing}"
        ));
    }
    Ok(admitted)
}

fn reverse_dependencies(nodes: &[Node]) -> BTreeMap<String, Vec<String>> {
    let mut reverse = BTreeMap::<_, Vec<_>>::new();
    for node in nodes {
        for dependency in &node.dependencies {
            reverse
                .entry(dependency.clone())
                .or_default()
                .push(node.id.clone());
        }
    }
    reverse
}

fn configuration(selected: Option<(&Member, &BTreeSet<String>)>) -> String {
    let Some((member, features)) = selected else {
        return "configured workspace".to_owned();
    };
    let mut explicit: Vec<_> = features
        .iter()
        .filter(|name| name.as_str() != "default")
        .map(String::as_str)
        .collect();
    if member.features.contains_key("default") && !features.contains("default") {
        explicit.insert(0, "no default features");
    }
    if explicit.is_empty() {
        "default".to_owned()
    } else {
        explicit.join(",")
    }
}

fn manifest_input(file: &WorkspacePath) -> bool {
    let path = file.as_str();
    matches!(
        path.rsplit('/').next(),
        Some("Cargo.toml" | "Cargo.lock" | "rust-toolchain" | "rust-toolchain.toml")
    ) || path.ends_with(".cargo/config.toml")
        || path.ends_with(".cargo/config")
}

pub(super) fn metadata(cargo: &Path, root: &Path, manifest: &Path, stop: &dyn Fn() -> bool) -> Result<Vec<Package>, NoAnswer> {
    let packages = report(cargo, root, manifest, stop)?.packages;
    Ok(packages.into_iter().map(|member| member.package).collect())
}

/// What Cargo reports of the workspace of `manifest`, all of it inside `root`.
pub(super) fn report(cargo: &Path, root: &Path, manifest: &Path, stop: &dyn Fn() -> bool) -> Result<Metadata, NoAnswer> {
    let canonical = manifest
        .canonicalize()
        .map_err(|error| NoAnswer::Failed(FailureKind::Permanent, error.to_string()))?;
    if !canonical.starts_with(root) {
        return Err(NoAnswer::Failed(
            FailureKind::Permanent,
            "the manifest leads outside the workspace".to_owned(),
        ));
    }
    let asked = (cargo.to_path_buf(), Some(canonical.clone()));
    let kept = kept::printed(&asked);
    let began = kept::now();
    let bytes = kept
        .clone()
        .map_or_else(|| run_metadata(cargo, &canonical, stop), Ok)?;
    let report: Metadata =
        serde_json::from_slice(&bytes).map_err(|error| NoAnswer::Failed(FailureKind::Permanent, error.to_string()))?;
    if !report.workspace_root.starts_with(root)
        || report
            .packages
            .iter()
            .any(|member| !member.package.manifest_path.starts_with(root))
    {
        return Err(NoAnswer::Failed(
            FailureKind::Permanent,
            "Cargo reported a workspace outside admission".to_owned(),
        ));
    }
    if kept.is_none() {
        let manifests = report
            .packages
            .iter()
            .map(|member| member.package.manifest_path.as_path());
        kept::keep(
            asked,
            &bytes,
            kept::inputs(cargo, &report.workspace_root, manifests),
            began,
        );
    }
    Ok(report)
}

/// One `cargo metadata` run for the manifest, from the root of the file system.
fn run_metadata(cargo: &Path, manifest: &Path, stop: &dyn Fn() -> bool) -> Result<Vec<u8>, NoAnswer> {
    let args = [
        "metadata",
        "--offline",
        "--locked",
        "--no-deps",
        "--format-version",
        "1",
        "--manifest-path",
    ]
    .into_iter()
    .map(OsString::from)
    .chain([manifest.as_os_str().to_owned()])
    .collect();
    let environment = std::env::vars_os().collect();
    process::run(cargo, args, Path::new("/"), environment, stop)
}
