use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use code_contract::WorkspacePath;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::answer::closure::Target;
use crate::workspace;

pub(crate) const FILE: &str = "rust-project.json";

pub(crate) struct Project {
    pub(crate) digest: blake3::Hash,
    pub(crate) cargo_inventory: Option<Value>,
    targets: Vec<ConfiguredTarget>,
    description: Value,
}

struct ConfiguredTarget {
    manifest: WorkspacePath,
    root: WorkspacePath,
    edition: String,
    features: BTreeSet<String>,
}

#[derive(Deserialize)]
struct Description {
    crates: Vec<Crate>,
    sysroot_project: Sysroot,
}

#[derive(Deserialize)]
struct Sysroot {
    crates: Vec<Value>,
}

#[derive(Deserialize)]
struct Crate {
    root_module: PathBuf,
    edition: String,
    #[serde(default)]
    cfg: Vec<String>,
    is_workspace_member: Option<bool>,
    build: Option<Build>,
}

#[derive(Deserialize)]
struct Build {
    build_file: PathBuf,
}

impl Project {
    pub(crate) fn read(root: &Path) -> Result<Option<Self>, String> {
        contents(root)?
            .map(|text| Self::parse(root, text.as_bytes()).map_err(|error| format!("{FILE}: {error}")))
            .transpose()
    }

    fn parse(root: &Path, bytes: &[u8]) -> Result<Self, String> {
        let mut description: Value = serde_json::from_slice(bytes).map_err(|error| error.to_string())?;
        let cargo_inventory = description
            .as_object_mut()
            .and_then(|object| object.remove("code_cargo_inventory"));
        let facts = Description::deserialize(&description).map_err(|error| error.to_string())?;
        if facts.sysroot_project.crates.is_empty() {
            return Err("a source-only project needs an explicit sysroot crate graph".to_owned());
        }
        let mut targets = Vec::new();
        for krate in facts.crates {
            let Some(build) = krate.build else { continue };
            if krate.is_workspace_member == Some(false) {
                continue;
            }
            targets.push(ConfiguredTarget {
                manifest: local(root, &build.build_file)?,
                root: local(root, &krate.root_module)?,
                edition: krate.edition,
                features: krate
                    .cfg
                    .iter()
                    .filter_map(|cfg| cargo_feature(cfg))
                    .map(str::to_owned)
                    .collect(),
            });
        }
        Ok(Self { digest: blake3::hash(bytes), cargo_inventory, targets, description })
    }

    pub(crate) fn covers(&self, target: &Target, features: &BTreeSet<String>) -> bool {
        self.targets.iter().any(|known| {
            known.root == target.root
                && known.manifest == target.manifest
                && known.edition == target.edition
                && known.features == *features
        })
    }

    pub(super) fn options(&self) -> Value {
        json!({
            "linkedProjects": [self.description],
            "checkOnSave": false,
            "cachePriming": { "enable": true },
            "cargo": { "buildScripts": { "enable": false } },
            "procMacro": { "enable": false },
        })
    }

    pub(crate) fn current(root: &Path, expected: Option<blake3::Hash>) -> bool {
        contents(root).is_ok_and(|known| expected == known.map(|text| blake3::hash(text.as_bytes())))
    }
}

fn contents(root: &Path) -> Result<Option<String>, String> {
    let file = WorkspacePath::parse(FILE).map_err(|error| error.to_string())?;
    if workspace::missing_file(root, &file).map_err(|error| error.to_string())? {
        return Ok(None);
    }
    workspace::text(root, &file)
        .map(Some)
        .map_err(|error| format!("{FILE}: {error}"))
}

fn local(root: &Path, path: &Path) -> Result<WorkspacePath, String> {
    let relative = path.strip_prefix(root).unwrap_or(path);
    relative
        .to_str()
        .and_then(|path| WorkspacePath::parse(path).ok())
        .ok_or_else(|| {
            format!(
                "the configured workspace path {} is outside the workspace",
                path.display()
            )
        })
}

fn cargo_feature(cfg: &str) -> Option<&str> {
    cfg.strip_prefix("feature=\"")?.strip_suffix('"')
}
