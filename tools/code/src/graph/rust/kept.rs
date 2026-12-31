//! What Cargo last printed for a manifest, kept while nothing that Cargo read has changed: the
//! manifests, the lock, the configuration of Cargo, the program itself, and the folders in which
//! Cargo discovers members and targets. A rename asks for the same packages four times, and one
//! `cargo metadata` of a workspace of 60 packages takes half a second.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};

use quick_cache::sync::Cache;

use crate::workspace::FileState;

/// The folders of a package in which Cargo discovers targets, each also one level down.
const DISCOVERED: [&str; 5] = ["src", "src/bin", "tests", "examples", "benches"];

static PRINTED: LazyLock<Cache<Asked, Arc<Printed>>> = LazyLock::new(|| Cache::new(64));

/// A run of Cargo: its program, and the manifest that it reads where it reads one.
pub(super) type Asked = (PathBuf, Option<PathBuf>);

struct Printed {
    bytes: Vec<u8>,
    inputs: Vec<(PathBuf, Option<FileState>)>,
}

/// The bytes kept for the run, when every input is as it was.
pub(super) fn printed(asked: &Asked) -> Option<Vec<u8>> {
    let kept = PRINTED.get(asked)?;
    let same = kept
        .inputs
        .iter()
        .all(|(path, state)| FileState::at(path) == *state);
    same.then(|| kept.bytes.clone())
}

/// Keeps the bytes of a run that began at `began`, in seconds since 1970, unless one of its inputs
/// changed since shortly before then.
pub(super) fn keep(asked: Asked, bytes: &[u8], inputs: BTreeSet<PathBuf>, began: Option<i64>) {
    let Some(began) = began else { return };
    let inputs: Vec<_> = inputs
        .into_iter()
        .map(|path| {
            let state = FileState::at(&path);
            (path, state)
        })
        .collect();
    let settled = inputs
        .iter()
        .filter_map(|(_, state)| state.as_ref())
        .all(|state| state.is_settled(began));
    if settled {
        PRINTED.insert(asked, Arc::new(Printed { bytes: bytes.to_vec(), inputs }));
    }
}

/// The wall clock, in seconds since 1970.
pub(super) fn now() -> Option<i64> {
    ait_process::clock::wall_clock().map(|(now, _)| now.unix_seconds())
}

/// Everything that decides the packages of a workspace: `manifests` are those that Cargo named.
pub(super) fn inputs<'a>(cargo: &Path, workspace: &Path, manifests: impl Iterator<Item = &'a Path>) -> BTreeSet<PathBuf> {
    let mut inputs: BTreeSet<_> = std::env::var_os("CARGO_HOME")
        .map(PathBuf::from)
        .or_else(|| Some(std::env::home_dir()?.join(".cargo")))
        .into_iter()
        .chain([PathBuf::from("/.cargo")])
        .flat_map(|home| ["config", "config.toml"].map(|name| home.join(name)))
        .collect();
    inputs.extend([
        cargo.to_path_buf(),
        workspace.join("Cargo.toml"),
        workspace.join("Cargo.lock"),
    ]);
    let mut parents = BTreeSet::new();
    for manifest in manifests {
        let Some(package) = manifest.parent() else {
            continue;
        };
        inputs.extend([manifest.to_path_buf(), package.to_path_buf()]);
        for folder in DISCOVERED.map(|name| package.join(name)) {
            inputs.extend(folders(&folder));
            inputs.insert(folder);
        }
        parents.extend(
            package
                .ancestors()
                .skip(1)
                .take_while(|folder| folder.starts_with(workspace)),
        );
    }
    for parent in parents {
        // A pattern of members takes in a sibling as soon as it has a manifest.
        inputs.extend(
            folders(parent)
                .iter()
                .map(|sibling| sibling.join("Cargo.toml")),
        );
        inputs.insert(parent.to_path_buf());
    }
    inputs
}

fn folders(folder: &Path) -> Vec<PathBuf> {
    let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
    entries
        .filter(|entry| entry.file_type().is_ok_and(|kind| !kind.is_file()))
        .map(|entry| entry.path())
        .collect()
}
