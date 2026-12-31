use rayon::prelude::*;
use std::ffi::OsStr;

use super::{RECENT, RECORD};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// One build folder of the area, measured and judged by its record.
pub(super) struct Built {
    pub(super) path: PathBuf,
    pub(super) bytes: u64,
    /// The newest modification of a file in the folder.
    pub(super) newest: Option<SystemTime>,
    /// The workspace that the folder records, when its record names the root the folder is for.
    pub(super) workspace: Option<PathBuf>,
    /// Whether the recorded workspace no longer exists.
    pub(super) gone: bool,
    /// Whether this folder is the one being prepared, which the sweep never removes.
    pub(super) kept: bool,
}

/// Removes the build folders of `parent` that a workspace no longer needs. A folder that cannot
/// be removed stays: one stuck folder must not fail the start of the server whose own folder is
/// being prepared, and the disk cap settles it.
pub(super) fn sweep(parent: &Path, keep: &OsStr, budget: u64, now: SystemTime) {
    let area = area(parent, keep);
    for built in removals(&area, budget, now) {
        remove_unused(&built.path);
    }
}

/// The folders to remove, in order: every folder whose workspace is gone, then the least recently
/// written old folders, until the folders that remain fit the budget. It decides from what the
/// area measured and reads nothing itself.
pub(super) fn removals(area: &[Built], budget: u64, now: SystemTime) -> Vec<&Built> {
    let (gone, live): (Vec<&Built>, Vec<&Built>) = area.iter().partition(|built| built.gone);
    let mut total: u64 = live.iter().map(|built| built.bytes).sum();
    let mut old: Vec<&Built> = live
        .into_iter()
        .filter(|built| is_old(built, now))
        .collect();
    old.sort_by_key(|built| built.newest);
    let mut plan = gone;
    for built in old {
        if total <= budget {
            break;
        }
        total -= built.bytes;
        plan.push(built);
    }
    plan
}

/// Whether the budget may remove a folder: it names a workspace, it is not the one being
/// prepared, and nothing was written in it within [`RECENT`].
fn is_old(built: &Built, now: SystemTime) -> bool {
    !built.kept
        && built.workspace.is_some()
        && built
            .newest
            .is_some_and(|written| now.duration_since(written).is_ok_and(|age| age >= RECENT))
}

/// Every build folder of `parent`, measured.
fn area(parent: &Path, keep: &OsStr) -> Vec<Built> {
    // Measure independent workspaces concurrently. Keep enumeration order for
    // equal timestamps and finish the entire inventory before any deletion.
    let folders: Vec<_> = entries(parent)
        .filter_map(|(kind, entry)| kind.is_dir().then_some(entry))
        .collect();
    folders.par_iter().map(|entry| built(entry, keep)).collect()
}

fn built(entry: &fs::DirEntry, keep: &OsStr) -> Built {
    let path = entry.path();
    let name = entry.file_name();
    let (bytes, newest) = measure(&path);
    let workspace = recorded_root(&path, &name);
    let kept = name == keep;
    let gone = !kept
        && workspace
            .as_deref()
            .is_some_and(|root| root.try_exists().is_ok_and(|exists| !exists));
    Built { path, bytes, newest, workspace, gone, kept }
}

/// Removes a folder that nobody uses. Its record stays locked until the folder is gone, so one that
/// is taken into use after it was measured is left alone, and so is one without a record.
fn remove_unused(path: &Path) -> bool {
    let record = fs::File::open(path.join(RECORD));
    record.is_ok_and(|record| record.try_lock().is_ok() && fs::remove_dir_all(path).is_ok())
}

/// The bytes of the regular files of a folder, and the newest time that one was written.
pub(crate) fn measure(folder: &Path) -> (u64, Option<SystemTime>) {
    let mut bytes = 0;
    let mut newest = None;
    let mut pending = vec![folder.to_path_buf()];
    while let Some(next) = pending.pop() {
        let files = entries(&next).filter_map(|(kind, entry)| {
            if kind.is_dir() {
                pending.push(entry.path());
            }
            kind.is_file().then(|| entry.metadata().ok()).flatten()
        });
        for metadata in files {
            bytes += metadata.len();
            newest = newest.max(metadata.modified().ok());
        }
    }
    (bytes, newest)
}

/// The entries of a folder with their types. A folder or an entry that cannot be read gives none.
fn entries(folder: &Path) -> impl Iterator<Item = (fs::FileType, fs::DirEntry)> {
    fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| Some((entry.file_type().ok()?, entry)))
}

/// The workspace root that a build folder records. A record counts only when it names the root
/// that the folder's own name is the hash of: a folder whose record does not match was not made
/// for the workspace it names.
fn recorded_root(folder: &Path, name: &OsStr) -> Option<PathBuf> {
    let recorded = fs::read_to_string(folder.join(RECORD)).ok()?;
    let root = PathBuf::from(recorded);
    (name.to_str() == Some(folder_name(&root).as_str())).then_some(root)
}

/// The name of the build folder of a workspace: the hash of its root path.
pub(super) fn folder_name(root: &Path) -> String {
    blake3::hash(root.as_os_str().as_encoded_bytes())
        .to_hex()
        .to_string()
}

#[cfg(test)]
#[path = "../../tests/process/internal/cache_sweep.rs"]
mod process;
