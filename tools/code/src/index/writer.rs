//! The one writer of a workspace's index. It holds an exclusive lock file beside the database
//! while it writes; a second writer is refused with `Busy` and never waits. Each change of the
//! index is one transaction, so a reader sees a committed generation or none of the change.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{File, OpenOptions, TryLockError, create_dir_all};
use std::path::Path;

use code_contract::WorkspacePath;

use crate::cache::prepare_index_folder;

use super::facts;
use super::fault::IndexFault;
use super::location::{database_for, resolve_database};
use super::rows::MeaningRow;
use super::schema::ADVANCE;
use super::store::Store;

/// What one refresh did to the files of the workspace.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct Refreshed {
    /// Files whose digest changed, or that were new: their facts were read again.
    pub(crate) changed: usize,
    /// Files whose digest did not change: their rows were kept.
    pub(crate) kept: usize,
    /// Rows of files that are gone, with the semantic facts that rested on them.
    pub(crate) removed: usize,
}

pub(crate) struct Writer {
    store: Store,
    _lock: File,
}

impl Writer {
    /// Opens the index of the workspace at `root` in the index area `home`. A workspace that has no
    /// index yet first makes room for one: the folders that no workspace needs are removed.
    pub(crate) fn of_workspace(home: &Path, root: &Path) -> Result<Self, IndexFault> {
        let text = root
            .to_str()
            .ok_or_else(|| IndexFault::Failed("the workspace path is not UTF-8".to_owned()))?;
        let database = database_for(home, root);
        if !database.exists() {
            prepare_index_folder(home, root).map_err(|error| IndexFault::Failed(error.to_string()))?;
        }
        Self::open(&database, text)
    }

    /// Takes the writer lock of the database at `database` and opens it for `root`. `Busy` when
    /// another writer holds the lock.
    pub(crate) fn open(database: &Path, root: &str) -> Result<Self, IndexFault> {
        if let Some(folder) = database.parent() {
            create_dir_all(folder).map_err(fail)?;
        }
        let database = resolve_database(database).map_err(fail)?;
        let lock = lock_file(&database)?;
        match lock.try_lock() {
            Ok(()) => {}
            Err(TryLockError::WouldBlock) => return Err(IndexFault::Busy),
            Err(TryLockError::Error(error)) => return Err(IndexFault::Failed(error.to_string())),
        }
        let store = Store::open_or_create(&database, root)?;
        Ok(Self { store, _lock: lock })
    }

    /// Brings the file facts of `scope` (a file or a folder, or the whole workspace when it is `None`)
    /// up to the files `sources` holds: a file whose digest is unchanged keeps its row, a new or changed
    /// file is read again, and a row of the scope whose file is gone is removed with the semantic facts
    /// that rest on it. Rows outside the scope are never touched.
    pub(crate) fn refresh_scope(
        &mut self,
        scope: Option<&WorkspacePath>,
        sources: &BTreeMap<WorkspacePath, String>,
    ) -> Result<Refreshed, IndexFault> {
        refresh_rows(&mut self.store.connection, scope, sources)
    }

    /// Writes one semantic fact, replacing the one of its declaration.
    pub(crate) fn record_meaning(&mut self, row: &MeaningRow) -> Result<(), IndexFault> {
        let origin = serde_json::to_string(&row.origin).map_err(encoding)?;
        let meaning = serde_json::to_string(&row.meaning).map_err(encoding)?;
        let transaction = self.store.connection.transaction().map_err(fail)?;
        let known: bool = transaction
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM inputs WHERE snapshot = ?1)",
                [&row.snapshot],
                |r| r.get(0),
            )
            .map_err(fail)?;
        if !known {
            let basis = serde_json::to_string(&row.basis).map_err(encoding)?;
            transaction
                .execute(
                    "INSERT INTO inputs (snapshot, basis) VALUES (?1, ?2)",
                    [&row.snapshot, &basis],
                )
                .map_err(fail)?;
        }
        let changed = transaction.execute(
            "INSERT INTO meaning (file, name, snapshot, origin, facts) VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(file, name) DO UPDATE SET snapshot = excluded.snapshot, origin = excluded.origin, facts = excluded.facts
             WHERE (snapshot, origin, facts) != (excluded.snapshot, excluded.origin, excluded.facts)",
            [row.file.as_str(), row.name.as_str(), row.snapshot.as_str(), origin.as_str(), meaning.as_str()],
        ).map_err(fail)?;
        if changed != 0 {
            transaction.execute(ADVANCE, ()).map_err(fail)?;
        }
        transaction.commit().map_err(fail)
    }
}

fn lock_file(database: &Path) -> Result<File, IndexFault> {
    OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(database.with_extension("lock"))
        .map_err(|error| IndexFault::Failed(error.to_string()))
}

fn refresh_rows(
    connection: &mut rusqlite::Connection,
    scope: Option<&WorkspacePath>,
    sources: &BTreeMap<WorkspacePath, String>,
) -> Result<Refreshed, IndexFault> {
    let stored = stored_digests(connection)?;
    let transaction = connection.transaction().map_err(fail)?;
    let mut refreshed = Refreshed::default();
    for row in facts::changed_rows(sources, &stored) {
        let facts = serde_json::to_string(&row.outline).map_err(encoding)?;
        transaction
            .execute(
                "INSERT OR REPLACE INTO files (path, digest, facts) VALUES (?1, ?2, ?3)",
                [row.path.as_str(), row.digest.as_str(), facts.as_str()],
            )
            .map_err(fail)?;
        refreshed.changed += 1;
    }
    refreshed.kept = sources
        .len()
        .checked_sub(refreshed.changed)
        .ok_or_else(|| fail("the refresh produced more rows than source files"))?;
    let current: BTreeSet<&str> = sources.keys().map(WorkspacePath::as_str).collect();
    for path in stored
        .keys()
        .filter(|path| in_scope(path, scope) && !current.contains(path.as_str()))
    {
        for sql in [
            "DELETE FROM files WHERE path = ?1",
            "DELETE FROM meaning WHERE file = ?1",
        ] {
            transaction.execute(sql, [path.as_str()]).map_err(fail)?;
        }
        refreshed.removed += 1;
    }
    if refreshed.changed != 0 || refreshed.removed != 0 {
        transaction.execute(ADVANCE, ()).map_err(fail)?;
    }
    transaction.commit().map_err(fail)?;
    Ok(refreshed)
}

fn stored_digests(connection: &rusqlite::Connection) -> Result<BTreeMap<String, String>, IndexFault> {
    let mut statement = connection
        .prepare("SELECT path, digest FROM files")
        .map_err(fail)?;
    let rows = statement
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .map_err(fail)?;
    rows.collect::<rusqlite::Result<_>>().map_err(fail)
}

fn fail(error: impl std::fmt::Display) -> IndexFault {
    IndexFault::Failed(error.to_string())
}

fn encoding(error: impl std::fmt::Display) -> IndexFault {
    IndexFault::Failed(format!("a row could not be encoded: {error}"))
}

/// Whether a stored path lies under the scope: the scope itself, or a path inside its folder.
fn in_scope(path: &str, scope: Option<&WorkspacePath>) -> bool {
    scope.is_none_or(|scope| {
        path == scope.as_str()
            || path
                .strip_prefix(scope.as_str())
                .is_some_and(|rest| rest.starts_with('/'))
    })
}
