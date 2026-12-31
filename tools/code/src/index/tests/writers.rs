use super::super::fault::IndexFault;
use super::super::location::database_for;
use super::super::reader::Reader;
use super::super::writer::{Refreshed, Writer};
use super::fixtures::{damage, file, open_writer, reader_of, sources};
use std::collections::BTreeMap;
use std::path::Path;

#[test]
fn one_workspaces_index_is_never_read_for_another() {
    let folder = tempfile::tempdir().expect("a temporary folder");
    let home = folder.path();
    let first = database_for(home, Path::new("/work/first"));
    let second = database_for(home, Path::new("/work/second"));
    assert_ne!(first, second, "two roots name two databases");

    let mut writer = open_writer(&first, "/work/first");
    writer
        .refresh_scope(None, &sources(&[("a.ts", "export function f() {}")]))
        .expect("a refresh of the first workspace");
    drop(writer);
    assert!(Reader::open(&first, "/work/second").is_err());
    let mut reader = reader_of(&first, "/work/first");
    assert!(matches!(
        Writer::open(&first, "/work/second"),
        Err(IndexFault::Failed(reason)) if reason.contains("open reader")
    ));
    assert!(
        reader
            .file(&file("a.ts"))
            .expect("the original row")
            .is_some()
    );
    drop(reader);

    // A database that holds another workspace is never read: it is started again, empty.
    let mut writer = open_writer(&first, "/work/second");
    assert_eq!(
        writer
            .refresh_scope(None, &BTreeMap::new())
            .expect("an empty refresh"),
        Refreshed { changed: 0, kept: 0, removed: 0 }
    );
    drop(writer);
    let mut reader = reader_of(&first, "/work/second");
    assert_eq!(reader.files().expect("the files").len(), 0);
}

#[test]
fn a_damaged_database_is_rebuilt_on_the_next_write() {
    let folder = tempfile::tempdir().expect("a temporary folder");
    let database = folder.path().join("index.db");
    damage(&database);
    let mut writer = open_writer(&database, "/work/app");
    let refreshed = writer
        .refresh_scope(None, &sources(&[("a.ts", "export function f() {}")]))
        .expect("the rebuilt index takes the refresh");
    assert_eq!(refreshed, Refreshed { changed: 1, kept: 0, removed: 0 });
}

#[test]
fn a_writer_makes_the_folder_of_a_new_index() {
    let folder = tempfile::tempdir().expect("a temporary folder");
    let database = folder.path().join("index").join("index.db");
    let _writer = open_writer(&database, "/work/app");
    assert!(
        database.exists(),
        "a first show of a file writes the index, in a folder that does not exist yet"
    );
}

#[test]
fn a_second_writer_is_refused_and_the_index_is_not_read_while_it_is_missing() {
    let folder = tempfile::tempdir().expect("a temporary folder");
    let database = folder.path().join("index.db");
    assert!(
        Reader::open(&database, "/work/app")
            .expect("a missing index is not a fault")
            .is_none(),
        "a missing index has no rows: every fact is pending"
    );
    let _first = open_writer(&database, "/work/app");
    assert!(matches!(
        Writer::open(&database, "/work/app"),
        Err(IndexFault::Busy)
    ));
}

/// An upgrade leaves the index of the version before. A question must not be incomplete for it.
#[test]
fn the_index_of_another_version_is_no_index_until_it_is_written_again() {
    let folder = tempfile::tempdir().expect("a temporary folder");
    let database = folder.path().join("index.db");
    drop(open_writer(&database, "/work/app"));
    let connection = rusqlite::Connection::open(&database).expect("the database");
    connection
        .execute("UPDATE meta SET value = 'older' WHERE key = 'schema'", [])
        .expect("another schema");
    drop(connection);
    assert!(matches!(Reader::open(&database, "/work/app"), Ok(None)));

    let mut writer = open_writer(&database, "/work/app");
    writer
        .refresh_scope(None, &sources(&[("a.ts", "export function f() {}")]))
        .expect("a refresh");
    drop(writer);
    let mut reader = reader_of(&database, "/work/app");
    assert_eq!(reader.files().expect("the files").len(), 1);
}
