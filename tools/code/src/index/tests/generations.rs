use super::super::fault::IndexFault;
use super::super::schema::ADVANCE;
use super::fixtures::{
    assert_retained, committed_store, damage, marker, open_writer, reader_of, sources, writable_store, writer_with,
};

#[test]
fn reopening_keeps_identity_and_rebuilding_equal_rows_replaces_it() {
    let folder = tempfile::tempdir().expect("a temporary folder");
    let database = folder.path().join("index.db");
    let input = [("a.ts", "export const g = 1;")];
    drop(writer_with(&database, &input));
    let incarnation = marker(&database, "incarnation");
    let generation = marker(&database, "generation");
    let mut reader = reader_of(&database, "/work/app");
    let identity = *reader.generation();
    let original = reader.dump().expect("file rows");
    drop(reader);

    drop(writer_with(&database, &input));
    assert_eq!(marker(&database, "incarnation"), incarnation);
    assert_eq!(marker(&database, "generation"), generation);
    assert_eq!(reader_of(&database, "/work/app").generation(), &identity);

    damage(&database);
    drop(writer_with(&database, &input));
    assert_eq!(
        reader_of(&database, "/work/app")
            .dump()
            .expect("rebuilt rows"),
        original
    );
    assert_ne!(marker(&database, "incarnation"), incarnation);
    assert_ne!(marker(&database, "generation"), generation);

    let replacement = writable_store(&database);
    replacement
        .connection
        .execute(
            "UPDATE meta SET value = ?1 WHERE key = 'generation'",
            [generation.as_str()],
        )
        .expect("force reuse of the old generation value");
    drop(replacement);
    assert_eq!(marker(&database, "generation"), generation);
    assert_ne!(marker(&database, "incarnation"), incarnation);
    assert_ne!(reader_of(&database, "/work/app").generation(), &identity);
}

#[test]
fn an_interrupted_generation_never_replaces_the_committed_rows_or_marker() {
    let (folder, database, mut store, before) = committed_store();
    {
        let transaction = store.connection.transaction().expect("begin refresh");
        assert_eq!(
            transaction
                .execute("DELETE FROM files", [])
                .expect("stage deletion"),
            1
        );
        assert_eq!(transaction.execute(ADVANCE, []).expect("stage marker"), 1);
        let during: i64 = transaction
            .query_row("SELECT count(*) FROM files", [], |row| row.get(0))
            .expect("staged count");
        assert_eq!(during, 0);
    }
    drop(store);

    assert_retained(folder.path(), &database, &before);
}

#[test]
fn a_failed_refresh_leaves_the_preceding_generation_readable() {
    let (folder, database, store, before) = committed_store();
    store
        .connection
        .execute(
            "CREATE TRIGGER reject_second_file BEFORE INSERT ON files
         WHEN NEW.path = 'z.ts' BEGIN SELECT RAISE(ABORT, 'staged write fault'); END",
            (),
        )
        .expect("a fault after the first path");
    drop(store);

    let mut writer = open_writer(&database, "/work/app");
    let result = writer.refresh_scope(
        None,
        &sources(&[
            ("a.ts", "export const g = 2;"),
            ("z.ts", "export const z = 1;"),
        ]),
    );
    assert!(matches!(result, Err(IndexFault::Failed(reason)) if reason.contains("staged write fault")));
    drop(writer);

    assert_retained(folder.path(), &database, &before);
}

#[test]
fn meanings_share_inputs_and_only_a_real_change_invalidates_a_cursor() {
    use super::fixtures::{file, meaning_of};
    use crate::index::Basis;

    let folder = tempfile::tempdir().expect("workspace");
    let database = folder.path().join("index.db");
    let mut writer = open_writer(&database, "/work/app");
    let basis =
        |version: &str| vec![Basis { file: file("a.ts"), digest: blake3::hash(version.as_bytes()).to_hex().to_string() }];
    let original = meaning_of("a.ts", basis("A"));
    let other = meaning_of("b.ts", basis("A"));
    writer.record_meaning(&original).expect("first");
    writer.record_meaning(&other).expect("second");
    let generation = marker(&database, "generation");
    writer.record_meaning(&original).expect("same");
    assert_eq!(generation, marker(&database, "generation"));
    let count = || {
        writable_store(&database)
            .connection
            .query_row("SELECT COUNT(*) FROM inputs", [], |row| {
                row.get::<_, i64>(0)
            })
            .expect("stored bases")
    };
    assert_eq!(count(), 1);
    drop(writer);
    let mut writer = open_writer(&database, "/work/app");
    writer
        .record_meaning(&meaning_of("a.ts", basis("B")))
        .expect("replace");
    assert_ne!(generation, marker(&database, "generation"));
    assert_eq!(count(), 2);
    writer.record_meaning(&original).expect("return");
    assert_eq!(count(), 1);
    let mut reader = reader_of(&database, "/work/app");
    assert_eq!(
        reader.meaning(&file("a.ts"), "g").expect("first"),
        Some(original)
    );
    assert_eq!(
        reader.meaning(&file("b.ts"), "g").expect("second"),
        Some(other)
    );
}
