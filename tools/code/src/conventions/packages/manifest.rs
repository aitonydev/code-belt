use super::super::{FRAMEWORKS, Framework};
use serde::Deserialize;
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet};

pub(in crate::conventions) fn entry_points(source: &[u8]) -> Result<BTreeMap<String, Vec<String>>, String> {
    let manifest: Value = serde_json::from_slice(source).map_err(|error| error.to_string())?;
    let object = manifest
        .as_object()
        .ok_or("package.json must contain an object")?;
    let mut entries = BTreeMap::new();
    if let Some(exports) = object.get("exports") {
        read_exports(exports, &mut entries)?;
    } else {
        for field in ["main", "types"] {
            if let Some(target) = object.get(field) {
                let target = target
                    .as_str()
                    .ok_or_else(|| format!("package.json {field} must be a string"))?;
                entries.insert(field.to_owned(), vec![target.to_owned()]);
            }
        }
    }
    Ok(entries)
}

fn read_exports(value: &Value, entries: &mut BTreeMap<String, Vec<String>>) -> Result<(), String> {
    match value.as_object() {
        Some(map) if map.keys().any(|key| key.starts_with('.')) => read_subpath_exports(map, entries),
        _ => {
            entries.insert(".".to_owned(), collect_targets(value)?);
            Ok(())
        }
    }
}

fn read_subpath_exports(map: &Map<String, Value>, entries: &mut BTreeMap<String, Vec<String>>) -> Result<(), String> {
    for (name, targets) in map {
        if !name.starts_with('.') {
            return Err("package.json exports mixes subpath and condition keys".to_owned());
        }
        let found = collect_targets(targets)?;
        if entries.insert(name.to_owned(), found).is_some() {
            return Err(format!("package.json repeats export entry {name:?}"));
        }
    }
    Ok(())
}

fn collect_targets(value: &Value) -> Result<Vec<String>, String> {
    let mut targets = BTreeSet::new();
    gather_targets(value, &mut targets)?;
    if targets.is_empty() {
        return Err("package.json exports entry has no string target".to_owned());
    }
    Ok(targets.into_iter().collect())
}

fn gather_targets(value: &Value, targets: &mut BTreeSet<String>) -> Result<(), String> {
    match value {
        Value::String(target) => {
            targets.insert(target.clone());
        }
        Value::Array(values) => {
            for value in values {
                gather_targets(value, targets)?;
            }
        }
        Value::Object(values) => {
            for value in values.values() {
                gather_targets(value, targets)?;
            }
        }
        Value::Null | Value::Bool(_) | Value::Number(_) => {
            return Err("package.json exports contains a non-string target".to_owned());
        }
    }
    Ok(())
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Manifest {
    #[serde(default)]
    pub(super) name: Option<String>,
    #[serde(default)]
    pub(super) dependencies: Map<String, Value>,
    #[serde(default)]
    dev_dependencies: Map<String, Value>,
    #[serde(default)]
    peer_dependencies: Map<String, Value>,
    #[serde(default)]
    optional_dependencies: Map<String, Value>,
    pub(super) workspaces: Option<Workspaces>,
}

impl Manifest {
    pub(super) fn has_dependencies(&self) -> bool {
        [
            &self.dependencies,
            &self.dev_dependencies,
            &self.peer_dependencies,
            &self.optional_dependencies,
        ]
        .iter()
        .any(|declared| !declared.is_empty())
    }

    fn declares(&self, package: &str) -> bool {
        self.dependencies.contains_key(package) || self.dev_dependencies.contains_key(package)
    }

    pub(super) fn frameworks(&self) -> impl Iterator<Item = &'static Framework> {
        // Fallow's ExpoPlugin yields to ExpoRouterPlugin in a router app.
        // A separate package can still require plain Expo in the same workspace.
        let router = self.declares("expo-router");
        FRAMEWORKS
            .iter()
            .filter(move |framework| self.declares(framework.package) && !(router && framework.package == "expo"))
    }
}

#[derive(Deserialize)]
#[serde(untagged)]
pub(super) enum Workspaces {
    List(Vec<String>),
    WithOptions { packages: Vec<String> },
}

/// Whether a manifest declares `package` among its dependencies or development dependencies.
pub(in crate::conventions) fn declares(bytes: &[u8], package: &str) -> bool {
    serde_json::from_slice::<Manifest>(bytes).is_ok_and(|manifest| manifest.declares(package))
}

#[cfg(test)]
pub(in crate::conventions) fn detected(text: &str) -> Result<Vec<&'static str>, serde_json::Error> {
    let manifest: Manifest = serde_json::from_str(text)?;
    Ok(manifest
        .frameworks()
        .map(|framework| framework.plugin)
        .collect())
}
