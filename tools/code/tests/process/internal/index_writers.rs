use super::fixtures::{open_writer, reader_of, sources};
use crate::index::{IndexFault, Reader, Writer, database_for};
use std::fs::{self, OpenOptions};
use std::os::unix::fs::{PermissionsExt, symlink};

#[test]
fn a_linked_parent_shares_the_index_and_its_writer_lock() {
    let folder = tempfile::tempdir().expect("cache folder");
    let real = folder.path().canonicalize().expect("resolved cache folder");
    let alias = real.join("cache-alias");
    symlink(&real, &alias).expect("linked cache folder");
    let database = alias.join("index.db");

    let mut writer = open_writer(&database, "/work/app");
    assert!(matches!(
        Writer::open(&real.join("index.db"), "/work/app"),
        Err(IndexFault::Busy)
    ));
    writer
        .refresh_scope(None, &sources(&[("a.ts", "export const a = 3;")]))
        .expect("a committed row through the linked parent");
    let mut reader = reader_of(&database, "/work/app");
    assert_eq!(reader.files().expect("the committed rows").len(), 1);

    let linked_database = real.join("linked.db");
    symlink(&database, &linked_database).expect("linked database file");
    fs::write(linked_database.with_extension("read.lock"), []).expect("the linked database lock");
    assert!(matches!(
        Reader::open(&linked_database, "/work/app"),
        Err(IndexFault::Failed(_))
    ));
    assert!(matches!(
        Writer::open(&linked_database, "/work/app"),
        Err(IndexFault::Failed(_))
    ));
    assert!(
        fs::symlink_metadata(&linked_database)
            .expect("the linked database was left in place")
            .is_symlink()
    );
}

#[test]
fn a_writer_must_be_able_to_write_the_database_it_opens() {
    let folder = tempfile::tempdir().expect("cache folder");
    let database = folder.path().join("index.db");
    drop(open_writer(&database, "/work/app"));
    fs::set_permissions(&database, fs::Permissions::from_mode(0o444)).expect("write-protected database");

    // A privileged test account can still write past these mode bits.
    match OpenOptions::new().write(true).open(&database) {
        Ok(_) => drop(open_writer(&database, "/work/app")),
        Err(error) => {
            assert_eq!(error.kind(), std::io::ErrorKind::PermissionDenied);
            assert!(matches!(
                Writer::open(&database, "/work/app"),
                Err(IndexFault::Failed(reason)) if reason == "the index database is read-only"
            ));
        }
    }
    assert_eq!(
        reader_of(&database, "/work/app")
            .files()
            .expect("the read-only database can still be read")
            .len(),
        0
    );
}

#[test]
fn a_new_writer_leaves_the_previous_engine_and_its_sidecars_alone() {
    let folder = tempfile::tempdir().expect("cache");
    let root = folder.path().join("project");
    fs::create_dir(&root).expect("workspace");
    let home = folder.path().join("cache");
    let database = database_for(&home, &root);
    let parent = database.parent().expect("cache folder");
    fs::create_dir_all(parent).expect("cache created");
    let legacy = ["index.db", "index.db-wal", "index.db-tshm"];
    for name in legacy {
        fs::write(parent.join(name), b"previous engine").expect("old artifact");
    }
    let mut writer = Writer::of_workspace(&home, &root).expect("new index");
    writer
        .refresh_scope(None, &sources(&[("a.ts", "export const a = 3;")]))
        .expect("commit");
    drop(writer);
    let mut reader = reader_of(&database, root.to_str().unwrap());
    assert_eq!(reader.files().unwrap().len(), 1);
    for name in legacy {
        assert_eq!(fs::read(parent.join(name)).unwrap(), b"previous engine");
    }
}
