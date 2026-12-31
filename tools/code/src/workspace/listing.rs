//! The entries of a walk, kept while the folder tree is as it was. A question needs the walk several
//! times, and the next question needs it again. A folder has another time of change after an entry of
//! it was added, removed or renamed, so the states of the folders and of the files with the rules of
//! Git say whether a new walk would find anything else. They are a tenth of the files.

use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};

use ignore::DirEntry;
use quick_cache::{Weighter, sync::Cache};
use rayon::prelude::*;

use super::digests::FileState;
use super::walk::{Entry, walked};
use crate::syntax::recent::ONE_SHARD;

/// The walks of a few dozen worktrees of a large repository.
const KEPT_BYTES: u64 = 64 * 1024 * 1024;

static LISTINGS: LazyLock<Cache<PathBuf, Arc<Listing>, Bytes>> =
    LazyLock::new(|| Cache::with_weighter(ONE_SHARD, KEPT_BYTES, Bytes));

struct Listing {
    entries: Vec<DirEntry>,
    /// Each folder of the walk, and each file that decides what Git ignores in it. `None`: there is no
    /// such file.
    deciding: Vec<(PathBuf, Option<FileState>)>,
}

#[derive(Clone)]
struct Bytes;

impl Weighter<PathBuf, Arc<Listing>> for Bytes {
    fn weight(&self, _: &PathBuf, listing: &Arc<Listing>) -> u64 {
        // The path in the middle stands for the length of each.
        let path = listing
            .entries
            .get(listing.entries.len() / 2)
            .map_or(0, |entry| entry.path().as_os_str().len());
        let entries = listing.entries.len() * (size_of::<DirEntry>() + path);
        let deciding = listing.deciding.len() * (size_of::<(PathBuf, Option<FileState>)>() + path);
        u64::try_from(entries + deciding).unwrap_or(u64::MAX)
    }
}

/// Every entry of the walk under a folder, as `walked` gives them.
pub(crate) fn entries(folder: &Path) -> Vec<Entry> {
    entries_at(folder, || {
        ait_process::clock::wall_clock().map(|(now, _)| now.unix_seconds())
    })
}

/// `entries`, with the clock that says whether the folders are settled.
fn entries_at(folder: &Path, now: impl FnOnce() -> Option<i64>) -> Vec<Entry> {
    if let Some(kept) = LISTINGS.get(folder).filter(|kept| kept.is_current()) {
        return kept.entries.iter().cloned().map(Ok).collect();
    }
    let began = now();
    let found = walked(folder);
    if let Some(listing) = began.and_then(|began| Listing::of(folder, &found, began)) {
        LISTINGS.insert(folder.to_path_buf(), Arc::new(listing));
    }
    found
}

impl Listing {
    /// `None`: the walk could not enter every folder, or a folder changed so near its beginning, at
    /// `began`, that a later change could give it the same state.
    fn of(folder: &Path, found: &[Entry], began: i64) -> Option<Self> {
        let entries: Vec<_> = found
            .iter()
            .map(|entry| entry.as_ref().ok().cloned())
            .collect::<Option<_>>()?;
        let is_folder = |entry: &&DirEntry| entry.file_type().is_some_and(|kind| kind.is_dir());
        entries.first().filter(is_folder)?;
        let within = entries.par_iter().filter(is_folder).flat_map_iter(|entry| {
            let folder = entry.path();
            // Rules that are added to a folder of the walk are another entry of it.
            let rules = Some(folder.join(".gitignore")).filter(|rules| rules.exists());
            let repository = folder
                .join(".git")
                .exists()
                .then(|| repository_rules(folder));
            std::iter::once(folder.to_path_buf())
                .chain(rules)
                .chain(repository.into_iter().flatten())
        });
        let above: Vec<_> = folder
            .ancestors()
            .skip(1)
            .flat_map(|above| std::iter::once(above.join(".gitignore")).chain(repository_rules(above)))
            .collect();
        let deciding: Vec<_> = within
            .chain(above)
            .map(|path| {
                let state = FileState::at(&path);
                (path, state)
            })
            .collect();
        deciding
            .iter()
            .filter_map(|(_, state)| state.as_ref())
            .all(|state| state.is_settled(began))
            .then_some(Self { entries, deciding })
    }

    fn is_current(&self) -> bool {
        self.deciding
            .par_iter()
            .with_min_len(64)
            .all(|(path, state)| FileState::at(path) == *state)
    }
}

/// The files of the repository of a folder that decide what Git ignores below it. The folder `.git`
/// itself changes at each command of Git; a file `.git` names the folder of a worktree, whose
/// `commondir` names the repository.
fn repository_rules(folder: &Path) -> Vec<PathBuf> {
    let git = folder.join(".git");
    if !git.is_file() {
        return vec![git.join("info/exclude")];
    }
    let Some(own) = worktree_folder(&git) else {
        return vec![git];
    };
    let shared = own.join("commondir");
    let excluded = std::fs::read_to_string(&shared)
        .map_or_else(|_| own.clone(), |named| own.join(named.trim()))
        .join("info/exclude");
    vec![git, shared, excluded]
}

/// The folder that a file `.git` names.
fn worktree_folder(git: &Path) -> Option<PathBuf> {
    let text = std::fs::read_to_string(git).ok()?;
    Some(git.parent()?.join(text.strip_prefix("gitdir:")?.trim()))
}

#[cfg(test)]
#[path = "../../tests/process/internal/listing.rs"]
mod process;
