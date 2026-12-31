//! What Fallow last printed for a run, kept while nothing that it can read has changed: each file of
//! the workspace, the installed packages and generated files beside each manifest, and the settings
//! of Git that hide a file. Fallow reads the whole workspace again at every run, and most questions
//! follow one another with no edit between.

use std::collections::{BTreeSet, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};

use quick_cache::sync::Cache;
use rayon::prelude::*;

use crate::graph::process::Exit;
use crate::workspace::{self, FileState};

/// The reports of the workspaces that agents ask about at once, a few for each.
static PRINTED: LazyLock<Cache<Asked, Arc<Printed>>> = LazyLock::new(|| Cache::new(128));

/// A run of Fallow: its program, the workspace and the arguments.
pub(super) type Asked = (PathBuf, PathBuf, Vec<String>);

struct Printed {
    exit: Exit,
    inputs: blake3::Hash,
}

/// The state of everything that a run could read.
pub(super) struct Inputs {
    digest: blake3::Hash,
    /// Whether every later write gives a file another state.
    settled: bool,
}

/// What Fallow printed for the run when its inputs were these.
pub(super) fn printed(asked: &Asked, inputs: &Inputs) -> Option<Exit> {
    let kept = PRINTED.get(asked)?;
    (kept.inputs == inputs.digest).then(|| kept.exit.clone())
}

/// Keeps what the run printed. `inputs` were read before it began.
pub(super) fn keep(asked: Asked, inputs: &Inputs, exit: &Exit) {
    if inputs.settled {
        PRINTED.insert(
            asked,
            Arc::new(Printed { exit: exit.clone(), inputs: inputs.digest }),
        );
    }
}

impl Inputs {
    /// The inputs as they are at `now`, in seconds since 1970. `None`: a folder of the workspace
    /// cannot be read, so a change in it would not be seen.
    pub(super) fn of(root: &Path, now: i64) -> Option<Self> {
        let walked = workspace::entries(root)
            .into_iter()
            .filter(|entry| {
                entry.as_ref().map_or(true, |entry| {
                    !entry.file_type().is_some_and(|kind| kind.is_dir())
                })
            })
            .map(|entry| entry.map(ignore::DirEntry::into_path))
            .collect::<Result<BTreeSet<_>, _>>()
            .ok()?;
        let beside = beside_manifests(root, &walked);
        let paths: Vec<_> = walked
            .into_iter()
            .chain(beside)
            .chain(settings(root))
            .collect();
        let states: Vec<_> = paths.par_iter().map(|path| FileState::at(path)).collect();
        let mut hasher = blake3::Hasher::new();
        for (path, state) in paths.iter().zip(&states) {
            hasher.update(path.as_os_str().as_encoded_bytes());
            hasher.update(&[0]);
            if let Some(state) = state {
                state.digest_into(&mut hasher);
            }
        }
        let settled = states.iter().flatten().all(|state| state.is_settled(now));
        Some(Self { digest: hasher.finalize(), settled })
    }
}

/// What the walk leaves out beside each manifest, with the entries of each such folder: installed
/// packages, which an install replaces, and what a framework generates.
fn beside_manifests(root: &Path, walked: &BTreeSet<PathBuf>) -> Vec<PathBuf> {
    let folders: HashSet<&Path> = walked.iter().filter_map(|path| path.parent()).collect();
    let packages = walked
        .iter()
        .filter(|path| path.file_name().is_some_and(|name| name == "package.json"))
        .filter_map(|path| path.parent())
        .chain([root])
        .collect::<BTreeSet<_>>();
    let mut found = Vec::new();
    for hidden in packages.into_iter().flat_map(children) {
        if hidden.ends_with(".git") || walked.contains(&hidden) || folders.contains(hidden.as_path()) {
            continue;
        }
        for entry in children(&hidden) {
            // The packages of one publisher share a folder.
            let shared = entry
                .file_name()
                .is_some_and(|name| name.as_encoded_bytes().starts_with(b"@"));
            found.extend(shared.then(|| children(&entry)).into_iter().flatten());
            found.push(entry);
        }
        found.push(hidden);
    }
    found
}

fn children(folder: &Path) -> Vec<PathBuf> {
    let mut entries: Vec<_> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .collect();
    entries.sort();
    entries
}

/// The files outside the walk that decide which files Git ignores, and how a manifest inherits.
fn settings(root: &Path) -> Vec<PathBuf> {
    let above = root
        .ancestors()
        .skip(1)
        .flat_map(|folder| [".gitignore", "package.json", "tsconfig.json"].map(|name| folder.join(name)));
    let home = std::env::home_dir()
        .into_iter()
        .flat_map(|home| [".gitconfig", ".config/git/config", ".config/git/ignore"].map(|name| home.join(name)));
    let own = [".git", ".git/config", ".git/info/exclude"].map(|name| root.join(name));
    // The folder of Git changes at each of its commands, and only these two files decide.
    above
        .chain(home)
        .chain(own.into_iter().filter(|path| !path.is_dir()))
        .collect()
}

#[cfg(test)]
#[path = "../../tests/process/internal/fallow_reports.rs"]
mod process;
