use super::super::location::resolve_database;
use super::super::reader::Reader;
use super::super::rows::{Basis, MeaningRow, meaning_row};
use super::super::store::Store;
use super::super::writer::{Refreshed, Writer};
use code_contract::WorkspacePath;
use std::collections::BTreeMap;
use std::path::Path;

pub(super) fn file(path: &str) -> WorkspacePath {
    WorkspacePath::parse(path).expect("a path inside the workspace")
}

pub(super) fn sources(files: &[(&str, &str)]) -> BTreeMap<WorkspacePath, String> {
    files
        .iter()
        .map(|(path, text)| (file(path), (*text).to_owned()))
        .collect()
}

pub(super) fn open_writer(database: &Path, root: &str) -> Writer {
    Writer::open(database, root).expect("a writer opens the index")
}

/// The refresh of `files` into the scope of the whole folder, as a call of the writer does.
pub(super) fn refresh(writer: &mut Writer, files: &[(&str, &str)]) -> Refreshed {
    writer
        .refresh_scope(None, &sources(files))
        .expect("a refresh")
}

/// The counts of a refresh: the changed, kept and removed files.
pub(super) fn counts(changed: usize, kept: usize, removed: usize) -> Refreshed {
    Refreshed { changed, kept, removed }
}

pub(super) fn assert_matches_rebuild(database: &Path, rebuilt: &Path, input: &BTreeMap<WorkspacePath, String>) {
    let mut builder = open_writer(rebuilt, "/work/app");
    assert_eq!(
        builder.refresh_scope(None, input).expect("a full rebuild"),
        counts(input.len(), 0, 0)
    );
    drop(builder);
    let mut incremental = reader_of(database, "/work/app");
    assert_eq!(
        incremental.dump().expect("incremental rows"),
        reader_of(rebuilt, "/work/app")
            .dump()
            .expect("rebuilt rows")
    );
    let rows = incremental.files().expect("ordered rows");
    assert_eq!(rows.len(), input.len());
    for (row, (path, text)) in rows.iter().zip(input) {
        assert_eq!(&row.path, path);
        assert_eq!(row.digest, blake3::hash(text.as_bytes()).to_hex().as_str());
    }
}

/// A writer that has refreshed `files` into the database, as a call of the writer does.
pub(super) fn writer_with(database: &Path, files: &[(&str, &str)]) -> Writer {
    let mut writer = open_writer(database, "/work/app");
    writer
        .refresh_scope(None, &sources(files))
        .expect("a refresh");
    writer
}

/// The reader of a database that has been written.
pub(super) fn reader_of(database: &Path, root: &str) -> Reader {
    Reader::open(database, root)
        .expect("the index opens")
        .expect("the index exists")
}

/// Damages a database file, as a crash or another program would.
pub(super) fn damage(database: &Path) {
    std::fs::write(database, b"this is not a database of any index\n").expect("a damaged file");
}

pub(super) fn meaning_of(file_name: &str, basis: Vec<Basis>) -> MeaningRow {
    meaning_row(file_name, "g", basis)
}

pub(super) fn marker(database: &Path, key: &str) -> String {
    let (store, _) = Store::open_existing(database, "/work/app")
        .expect("the store opens")
        .expect("the store exists");
    store
        .connection
        .query_row("SELECT value FROM meta WHERE key = ?1", [key], |row| {
            row.get(0)
        })
        .expect("marker text")
}

const COMMITTED_INPUT: &[(&str, &str)] = &[("a.ts", "export const g = 1;")];

pub(super) fn writable_store(database: &Path) -> Store {
    let database = resolve_database(database).expect("the index directory resolves");
    Store::open_or_create(&database, "/work/app").expect("the store opens")
}

pub(super) fn committed_store() -> (tempfile::TempDir, std::path::PathBuf, Store, String) {
    let folder = tempfile::tempdir().expect("a temporary folder");
    let database = folder.path().join("index.db");
    drop(writer_with(&database, COMMITTED_INPUT));
    let generation = marker(&database, "generation");
    let store = writable_store(&database);
    (folder, database, store, generation)
}

pub(super) fn assert_retained(folder: &Path, database: &Path, generation: &str) {
    assert_eq!(marker(database, "generation"), generation);
    assert_matches_rebuild(
        database,
        &folder.join("rebuilt.db"),
        &sources(COMMITTED_INPUT),
    );
}
