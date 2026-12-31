//! The SQLite database of one workspace's index, its connection and recovery. A
//! database that is damaged, or that another workspace or another schema version owns, is deleted
//! and created again, because every row of it is derived.

use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions, TryLockError};
use std::path::Path;
use std::time::Duration;

use rusqlite::{Connection, ErrorCode, MAIN_DB, OpenFlags};

use super::fault::IndexFault;
use super::location::resolve_database;
use super::schema::{TABLES, VERSION};

const BUSY: Duration = Duration::from_secs(5);

pub(super) struct Store {
    pub(super) connection: Connection,
    _read_lock: Option<File>,
}

#[derive(Clone, Copy)]
enum OpenMode {
    Read,
    Write,
}

/// Why a database could not be opened as it is.
enum Opening {
    /// The file is not a database of this index: it is deleted and created again.
    Damaged(String),
    /// Another version of Code Belt wrote it. To a reader it is no index yet, and a writer starts it again.
    OtherSchema,
    /// The file may be fine, but this process cannot open it now.
    Failed(String),
}

impl From<rusqlite::Error> for Opening {
    fn from(error: rusqlite::Error) -> Self {
        let text = error.to_string();
        if matches!(
            error.sqlite_error_code(),
            Some(ErrorCode::NotADatabase | ErrorCode::DatabaseCorrupt)
        ) {
            Self::Damaged(text)
        } else {
            Self::Failed(text)
        }
    }
}

impl Opening {
    fn into_fault(self) -> IndexFault {
        match self {
            Self::Damaged(reason) | Self::Failed(reason) => IndexFault::Failed(reason),
            Self::OtherSchema => IndexFault::Failed("the database holds another schema".to_owned()),
        }
    }
}

impl Store {
    /// Opens the database of a workspace, creating it when it is missing. A damaged database, or
    /// one that belongs to another workspace or to another schema, is removed and rebuilt here.
    /// The writer supplies the resolved database path while holding its writer lock.
    pub(super) fn open_or_create(path: &Path, root: &str) -> Result<Self, IndexFault> {
        let recovery = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(path.with_extension("read.lock"))
            .map_err(io_fault)?;
        let opened = if path.try_exists().map_err(io_fault)? {
            Self::open_writable(path, root)
        } else {
            Self::create(path, root)
        };
        match opened {
            Ok(store) => Ok(store),
            Err(Opening::Damaged(_) | Opening::OtherSchema) => {
                // Replacing the database and its WAL must not race an open reader.
                recovery.try_lock().map_err(lock_fault)?;
                remove_files(path)?;
                Self::create(path, root).map_err(Opening::into_fault)
            }
            Err(failed) => Err(failed.into_fault()),
        }
    }

    /// Opens an existing database through a read-only connection. `None`: there is none yet of this
    /// schema.
    pub(super) fn open_existing(path: &Path, root: &str) -> Result<Option<(Self, blake3::Hash)>, IndexFault> {
        if !path.try_exists().map_err(io_fault)? {
            return Ok(None);
        }
        let path = resolve_database(path).map_err(io_fault)?;
        let lock = File::open(path.with_extension("read.lock")).map_err(io_fault)?;
        lock.try_lock_shared().map_err(lock_fault)?;
        let store = Self::connect_at(&path, OpenMode::Read, Some(lock)).map_err(Opening::into_fault)?;
        // Pin the marker and subsequent queries to one committed view.
        store.connection.execute_batch("BEGIN").map_err(io_fault)?;
        match check_marker(&store.connection, root) {
            Ok(generation) => Ok(Some((store, generation))),
            Err(Opening::OtherSchema) => Ok(None),
            Err(fault) => Err(fault.into_fault()),
        }
    }

    fn open_writable(path: &Path, root: &str) -> Result<Self, Opening> {
        let store = Self::connect_at(path, OpenMode::Write, None)?;
        check_marker(&store.connection, root)?;
        Ok(store)
    }

    fn create(path: &Path, root: &str) -> Result<Self, Opening> {
        let mut store = Self::connect_at(path, OpenMode::Write, None)?;
        let mode: String = store
            .connection
            .query_row("PRAGMA journal_mode=WAL", [], |row| row.get(0))?;
        if mode != "wal" {
            return Err(Opening::Failed(
                "the index needs write-ahead logging".to_owned(),
            ));
        }
        initialize(&mut store.connection, root)?;
        Ok(store)
    }

    fn connect_at(path: &Path, mode: OpenMode, read_lock: Option<File>) -> Result<Self, Opening> {
        let (access, wait) = match mode {
            OpenMode::Read => (OpenFlags::SQLITE_OPEN_READ_ONLY, Duration::ZERO),
            OpenMode::Write => (
                OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE,
                BUSY,
            ),
        };
        let connection = Connection::open_with_flags(path, access | OpenFlags::SQLITE_OPEN_NOFOLLOW)?;
        if matches!(mode, OpenMode::Write) && connection.is_readonly(MAIN_DB)? {
            return Err(Opening::Failed(
                "the index database is read-only".to_owned(),
            ));
        }
        connection.busy_timeout(wait)?;
        Ok(Self { connection, _read_lock: read_lock })
    }
}

fn io_fault(error: impl std::fmt::Display) -> IndexFault {
    IndexFault::Failed(error.to_string())
}

fn lock_fault(error: TryLockError) -> IndexFault {
    match error {
        TryLockError::WouldBlock => {
            IndexFault::Failed("the index replacement conflicts with an open reader or recovery".to_owned())
        }
        TryLockError::Error(error) => io_fault(error),
    }
}

fn check_marker(connection: &Connection, root: &str) -> Result<blake3::Hash, Opening> {
    let has_marker: bool = connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type = 'table' AND name = 'meta')",
        [],
        |row| row.get(0),
    )?;
    if !has_marker {
        return Err(Opening::Damaged(
            "the index has no committed marker".to_owned(),
        ));
    }
    let stored = read_meta(connection)?;
    if stored.get("root").map(String::as_str) != Some(root) {
        return Err(Opening::Damaged(
            "the database belongs to another workspace or has no workspace marker".to_owned(),
        ));
    }
    if stored.get("schema").map(String::as_str) != Some(VERSION) {
        return Err(Opening::OtherSchema);
    }
    let generation = marker_value(&stored, "generation")?;
    let incarnation = marker_value(&stored, "incarnation")?;
    let marker = (
        "code-index-generation/v1",
        [generation, incarnation, root, VERSION],
    );
    let bytes = serde_json::to_vec(&marker).map_err(|error| Opening::Failed(error.to_string()))?;
    Ok(blake3::hash(&bytes))
}

fn marker_value<'a>(stored: &'a BTreeMap<String, String>, key: &str) -> Result<&'a str, Opening> {
    stored
        .get(key)
        .filter(|value| value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit()))
        .map(String::as_str)
        .ok_or_else(|| Opening::Damaged(format!("the index has an invalid {key} marker")))
}

fn read_meta(connection: &Connection) -> Result<BTreeMap<String, String>, Opening> {
    let mut statement = connection.prepare("SELECT key, value FROM meta")?;
    let entries = statement.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
    Ok(entries.collect::<rusqlite::Result<_>>()?)
}

fn initialize(connection: &mut Connection, root: &str) -> Result<(), Opening> {
    let transaction = connection.transaction()?;
    transaction.execute_batch(TABLES)?;
    transaction.execute(
        "INSERT INTO meta (key, value) VALUES ('root', ?1), ('schema', ?2),
         ('incarnation', lower(hex(randomblob(32)))), ('generation', lower(hex(randomblob(32))))",
        [root, VERSION],
    )?;
    transaction.commit()?;
    Ok(())
}

/// Removes a database and its write-ahead log files, so that a new one starts empty.
fn remove_files(path: &Path) -> Result<(), IndexFault> {
    for suffix in ["", "-wal", "-shm", "-journal"] {
        let mut name = path.as_os_str().to_owned();
        name.push(suffix);
        match fs::remove_file(name) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(io_fault(error)),
        }
    }
    Ok(())
}
