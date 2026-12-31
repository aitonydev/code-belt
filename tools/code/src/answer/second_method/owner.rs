//! The package that owns a file, and the key of its export map that reaches the file. A `package.json`
//! names the package, whether it is private, and the export-map key that reaches a file. This module
//! reads a manifest that is already a value; the disk read is in `conventions`.

#[cfg(test)]
#[path = "owner_tests.rs"]
mod tests;

use serde_json::Value;

/// The package that owns a file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Owner {
    /// No `package.json` lies above the file, so no package can publish it.
    Standalone,
    Package {
        /// The package's name, or its folder when `package.json` names none.
        name: String,
        /// Whether `package.json` says `"private": true`.
        private: bool,
        /// The key of the export map that reaches the file, as written, for example `./*` or `.`.
        reach: Option<String>,
    },
}

/// The owner of a file, from the manifest of the package in `folder`. Pure, so that a test gives the
/// manifest as a value.
pub(crate) fn owner(folder: &str, file: &str, manifest: &Value) -> Owner {
    Owner::Package {
        name: package_name(manifest, folder),
        private: manifest.get("private") == Some(&Value::Bool(true)),
        reach: relative_to(folder, file).and_then(|relative| matching_key(manifest.get("exports")?, &relative)),
    }
}

/// The path of a file from its package's folder, in the form that export targets use: `./src/a.ts`.
fn relative_to(folder: &str, file: &str) -> Option<String> {
    let rest = if folder.is_empty() {
        file
    } else {
        file.strip_prefix(folder)?.strip_prefix('/')?
    };
    Some(format!("./{rest}"))
}

fn package_name(manifest: &Value, folder: &str) -> String {
    manifest.get("name").and_then(Value::as_str).map_or_else(
        || {
            if folder.is_empty() {
                ".".to_owned()
            } else {
                folder.to_owned()
            }
        },
        str::to_owned,
    )
}

/// The key of the first entry of the map with a target that reaches the file. Node reads an exact
/// subpath before a pattern, so the keys without `*` come first.
fn matching_key(exports: &Value, relative: &str) -> Option<String> {
    let mut entries = export_entries(exports);
    entries.sort_by_key(|(key, _)| key.contains('*'));
    entries
        .into_iter()
        .find(|(_, target)| {
            targets(target)
                .iter()
                .any(|target| target_reaches(target, relative))
        })
        .map(|(key, _)| key)
}

/// The entries of an export map. A value whose keys do not start with `.` is the target of the
/// root subpath, `"."`, as Node reads it.
fn export_entries(exports: &Value) -> Vec<(String, &Value)> {
    match exports {
        Value::Object(map) if map.keys().any(|key| key.starts_with('.')) => map
            .iter()
            .map(|(key, value)| (key.clone(), value))
            .collect(),
        other => vec![(".".to_owned(), other)],
    }
}

/// Every string target under a value: a string, a list of fallbacks, or the values of conditions.
fn targets(value: &Value) -> Vec<&str> {
    match value {
        Value::String(target) => vec![target.as_str()],
        Value::Array(items) => items.iter().flat_map(targets).collect(),
        Value::Object(conditions) => conditions.values().flat_map(targets).collect(),
        _ => Vec::new(),
    }
}

/// Whether a target reaches a file. A pattern has one `*`, which stands for a non-empty part of the
/// path.
fn target_reaches(target: &str, relative: &str) -> bool {
    match target.split_once('*') {
        None => target == relative,
        Some((before, after)) => {
            relative.len() > before.len() + after.len() && relative.starts_with(before) && relative.ends_with(after)
        }
    }
}
