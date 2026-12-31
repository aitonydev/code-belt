//! The reader of a workspace's index. It reads committed rows and never waits for a writer. Each
//! semantic fact is labelled with its freshness against the files as they are now.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use code_contract::{Freshness, Origin, WorkspacePath};

use super::Digests;
use super::fault::IndexFault;
use super::rows::{Basis, FileRow, Meaning, MeaningRow};
use super::store::Store;

pub(crate) struct Reader {
    store: Store,
    generation: blake3::Hash,
}

impl Reader {
    /// Opens the index of a workspace for reading. `Ok(None)`: no index has been written yet, so
    /// every fact of it is pending.
    pub(crate) fn open(database: &Path, root: &str) -> Result<Option<Self>, IndexFault> {
        Ok(Store::open_existing(database, root)?.map(|(store, generation)| Self { store, generation }))
    }

    /// Identifies the committed view held by this reader, including its workspace and store.
    pub(crate) const fn generation(&self) -> &blake3::Hash {
        &self.generation
    }

    /// Every file row, in the order of path.
    #[cfg(test)]
    pub(crate) fn files(&mut self) -> Result<Vec<FileRow>, IndexFault> {
        let mut statement = self
            .store
            .connection
            .prepare("SELECT path, digest, facts FROM files ORDER BY path")
            .map_err(fail)?;
        let mut rows = statement.query([]).map_err(fail)?;
        let mut files = Vec::new();
        while let Some(row) = rows.next().map_err(fail)? {
            files.push(file_row(row)?);
        }
        Ok(files)
    }

    /// The row of one file, when the index holds it.
    pub(crate) fn file(&mut self, path: &WorkspacePath) -> Result<Option<FileRow>, IndexFault> {
        let mut statement = self
            .store
            .connection
            .prepare("SELECT path, digest, facts FROM files WHERE path = ?1")
            .map_err(fail)?;
        let mut rows = statement.query([path.as_str()]).map_err(fail)?;
        match rows.next().map_err(fail)? {
            Some(row) => file_row(row).map(Some),
            None => Ok(None),
        }
    }

    /// The semantic fact of one declaration of a file, when the index holds it.
    pub(crate) fn meaning(&mut self, file: &WorkspacePath, name: &str) -> Result<Option<MeaningRow>, IndexFault> {
        let mut statement = self
            .store
            .connection
            .prepare("SELECT file, name, snapshot, basis, origin, facts FROM meaning LEFT JOIN inputs USING (snapshot) WHERE file = ?1 AND name = ?2")
            .map_err(fail)?;
        let mut rows = statement.query([file.as_str(), name]).map_err(fail)?;
        match rows.next().map_err(fail)? {
            Some(row) => meaning_row(row).map(Some),
            None => Ok(None),
        }
    }

    /// Every table of the index as text, in key order. Two indexes with equal dumps hold equal
    /// facts.
    #[cfg(test)]
    pub(crate) fn dump(&mut self) -> Result<String, IndexFault> {
        let files = self.files()?;
        let mut text = String::new();
        for file in files {
            text.push_str(&serde_json::to_string(&file).map_err(encoding)?);
            text.push('\n');
        }
        Ok(text)
    }
}

/// The freshness of a complete inventory, including added and removed inputs.
pub(crate) fn freshness(row: &MeaningRow, current: &Digests) -> Freshness {
    let known: BTreeMap<_, _> = row
        .basis
        .iter()
        .map(|entry| (&entry.file, entry.digest.as_str()))
        .collect();
    let files: BTreeSet<_> = known.keys().copied().chain(current.keys()).collect();
    let changed: Vec<_> = files
        .into_iter()
        .filter(|&file| {
            let now = current.get(file).map(blake3::Hash::to_hex);
            known.get(file).copied() != now.as_deref()
        })
        .cloned()
        .collect();
    let snapshot = row.snapshot.clone();
    if changed.is_empty() {
        Freshness::Fresh { snapshot }
    } else {
        Freshness::Stale { snapshot, changed }
    }
}

fn file_row(row: &rusqlite::Row<'_>) -> Result<FileRow, IndexFault> {
    let path: String = row.get(0).map_err(fail)?;
    let digest: String = row.get(1).map_err(fail)?;
    let facts: String = row.get(2).map_err(fail)?;
    Ok(FileRow {
        path: WorkspacePath::parse(&path).map_err(damaged)?,
        digest,
        outline: serde_json::from_str(&facts).map_err(damaged)?,
    })
}

fn meaning_row(row: &rusqlite::Row<'_>) -> Result<MeaningRow, IndexFault> {
    let file: String = row.get(0).map_err(fail)?;
    let name: String = row.get(1).map_err(fail)?;
    let snapshot: String = row.get(2).map_err(fail)?;
    let basis: String = row.get(3).map_err(fail)?;
    let origin: String = row.get(4).map_err(fail)?;
    let meaning: String = row.get(5).map_err(fail)?;
    Ok(MeaningRow {
        file: WorkspacePath::parse(&file).map_err(damaged)?,
        name,
        snapshot,
        basis: serde_json::from_str::<Vec<Basis>>(&basis).map_err(damaged)?,
        origin: serde_json::from_str::<Origin>(&origin).map_err(damaged)?,
        meaning: serde_json::from_str::<Meaning>(&meaning).map_err(damaged)?,
    })
}

fn fail(error: impl std::fmt::Display) -> IndexFault {
    IndexFault::Failed(error.to_string())
}

fn damaged(error: impl std::fmt::Display) -> IndexFault {
    IndexFault::Failed(format!("a row of the index is damaged: {error}"))
}

#[cfg(test)]
fn encoding(error: serde_json::Error) -> IndexFault {
    damaged(error)
}
