use super::super::{Framework, unavailable};
use super::manifest::{Manifest, Workspaces};
use crate::workspace;
use code_contract::{Gap, WorkspacePath};
use ignore::overrides::{Override, OverrideBuilder};
use serde::Deserialize;
use std::collections::BTreeSet;
use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf};

const PACKAGE: &str = "package.json";

const PNPM: &str = "pnpm-workspace.yaml";

#[derive(Deserialize)]
struct Pnpm {
    #[serde(default)]
    packages: Vec<String>,
}

pub(in crate::conventions) struct Enabled {
    pub(in crate::conventions) framework: &'static Framework,
    pub(in crate::conventions) directory: PathBuf,
}

#[derive(Default)]
pub(in crate::conventions) struct Declared {
    pub(in crate::conventions) required: Vec<Enabled>,
    pub(in crate::conventions) dependencies: bool,
}

impl Declared {
    fn include(&mut self, manifest: &Manifest, directory: &Path) {
        self.dependencies |= manifest.has_dependencies();
        self.required.extend(
            manifest
                .frameworks()
                .map(|framework| Enabled { framework, directory: directory.to_path_buf() }),
        );
    }
}

pub(in crate::conventions) fn declared(root: &Path, stop: &dyn Fn() -> bool) -> (Declared, Vec<Gap>) {
    let mut gaps = Vec::new();
    let manifest = match package(root, Path::new(PACKAGE)) {
        Ok(manifest) => manifest.unwrap_or_default(),
        Err(gap) => return (Declared::default(), vec![gap]),
    };
    let mut enabled = Declared::default();
    enabled.include(&manifest, Path::new(""));
    match membership(root, manifest.workspaces) {
        Ok(Some(members)) => scan(root, &members, stop, &mut enabled, &mut gaps),
        Ok(None) => {}
        Err(gap) => gaps.push(gap),
    }
    (enabled, gaps)
}

/// The name of every package whose manifest the workspace holds, or none when a manifest cannot be
/// read, so its name is unknown.
pub(in crate::conventions) fn package_names(root: &Path, stop: &dyn Fn() -> bool) -> Option<BTreeSet<String>> {
    let named = manifests(root, stop)?
        .into_iter()
        .filter_map(|manifest| manifest.name);
    Some(named.collect())
}

/// Whether no manifest of the workspace declares a package, so that none can be missing.
pub(in crate::conventions) fn declares_nothing(root: &Path, stop: &dyn Fn() -> bool) -> bool {
    manifests(root, stop).is_some_and(|manifests| !manifests.iter().any(Manifest::has_dependencies))
}

/// Every manifest that the workspace holds, or none when one cannot be read.
fn manifests(root: &Path, stop: &dyn Fn() -> bool) -> Option<Vec<Manifest>> {
    let mut manifests = Vec::new();
    for entry in workspace::entries(root) {
        let path = entry.ok()?.into_path();
        if path.file_name()? == PACKAGE {
            manifests.push(package(root, path.strip_prefix(root).ok()?).ok()??);
        }
    }
    (!stop()).then_some(manifests)
}

fn scan(root: &Path, members: &Override, stop: &dyn Fn() -> bool, enabled: &mut Declared, gaps: &mut Vec<Gap>) {
    for entry in workspace::entries(root).into_iter().take_while(|_| !stop()) {
        let entry = match entry {
            Ok(entry) => entry,
            Err(error) => {
                gaps.push(unreadable(Path::new(PACKAGE), &error.to_string()));
                continue;
            }
        };
        let Some(directory) = workspace_package(root, entry.path(), members) else {
            continue;
        };
        let file = directory.join(PACKAGE);
        package(root, &file)
            .and_then(|manifest| manifest.ok_or_else(|| unreadable(&file, "the manifest vanished while reading it")))
            .map_or_else(
                |gap| gaps.push(gap),
                |manifest| enabled.include(&manifest, directory),
            );
    }
}

fn workspace_package<'a>(root: &Path, path: &'a Path, members: &Override) -> Option<&'a Path> {
    let directory = path.strip_prefix(root).ok()?.parent()?;
    (path.file_name()? == PACKAGE && !directory.as_os_str().is_empty() && members.matched(directory, true).is_whitelist())
        .then_some(directory)
}

fn membership(root: &Path, npm: Option<Workspaces>) -> Result<Option<Override>, Gap> {
    let pnpm = Path::new(PNPM);
    let (file, patterns) = if let Some(text) = source(root, pnpm)? {
        let config: Option<Pnpm> =
            serde_saphyr::from_str(&text).map_err(|error| unreadable(pnpm, &format!("not valid workspace YAML: {error}")))?;
        (pnpm, config.map_or_else(Vec::new, |config| config.packages))
    } else {
        let Some(Workspaces::List(packages) | Workspaces::WithOptions { packages }) = npm else {
            return Ok(None);
        };
        (Path::new(PACKAGE), packages)
    };
    rules(root, &patterns).map_err(|reason| unreadable(file, &reason))
}

fn rules(root: &Path, patterns: &[String]) -> Result<Option<Override>, String> {
    if patterns.is_empty() {
        return Ok(None);
    }
    let mut rules = OverrideBuilder::new(root);
    for pattern in patterns {
        let (mark, glob) = pattern
            .strip_prefix('!')
            .map_or(("", pattern.as_str()), |glob| ("!", glob));
        let glob = glob
            .strip_prefix("./")
            .unwrap_or(glob)
            .trim_end_matches('/');
        if glob.is_empty()
            || Path::new(glob).is_absolute()
            || Path::new(glob)
                .components()
                .any(|part| part == Component::ParentDir)
        {
            return Err("a workspace pattern does not name paths inside the workspace".to_owned());
        }
        rules
            .add(&format!("{mark}/{glob}"))
            .map_err(|error| error.to_string())?;
    }
    rules.build().map(Some).map_err(|error| error.to_string())
}

pub(super) fn package(root: &Path, path: &Path) -> Result<Option<Manifest>, Gap> {
    source(root, path)?
        .map(|text| serde_json::from_str(&text).map_err(|error| unreadable(path, &format!("not valid JSON: {error}"))))
        .transpose()
}

pub(super) fn source(root: &Path, path: &Path) -> Result<Option<String>, Gap> {
    match std::fs::symlink_metadata(root.join(path)) {
        Ok(_) => {}
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(unreadable(path, &error.to_string())),
    }
    let name = path
        .to_str()
        .ok_or_else(|| unreadable(path, "the manifest path is not UTF-8"))?;
    let file = WorkspacePath::parse(name).map_err(|error| unreadable(path, &error.to_string()))?;
    workspace::text(root, &file)
        .map(Some)
        .map_err(|reason| unreadable(path, &reason))
}

fn unreadable(path: &Path, reason: &str) -> Gap {
    let path = path.display();
    unavailable(
        &format!("{path} ({})", ait_core::redact::redact(reason).text()),
        format!("fix {path}"),
    )
}
