use super::super::facts::digest;
use super::super::reader::freshness;
use super::super::rows::Basis;
use super::fixtures::{
    assert_matches_rebuild, counts, file, meaning_of, open_writer, reader_of, refresh, sources, writer_with,
};
use code_contract::Freshness;
use std::collections::BTreeMap;

#[test]
fn an_incremental_refresh_holds_the_same_rows_as_a_rebuild() {
    const IMPORT_B: &str = "import { f } from './a';\nexport const g = f;";
    const IMPORT_D: &str = "import { c } from './c';\nexport const g = c;";
    let folder = tempfile::tempdir().expect("a temporary folder");
    let incremental = folder.path().join("incremental.db");
    let mut writer = open_writer(&incremental, "/work/app");

    let initial = sources(&[
        ("a.ts", "export function f() {}"),
        ("b.ts", IMPORT_B),
        ("package.json", r#"{"type":"module"}"#),
    ]);
    let first = writer
        .refresh_scope(None, &initial)
        .expect("initial refresh");
    assert_eq!(first, counts(3, 0, 0));
    assert_matches_rebuild(&incremental, &folder.path().join("initial.db"), &initial);

    // An edit of one file, a new file, and a changed package input.
    let edited = sources(&[
        ("a.ts", "export function f2() {}"),
        ("b.ts", IMPORT_B),
        ("c.ts", "export const c = 1;"),
        ("package.json", r#"{"type":"commonjs"}"#),
    ]);
    let second = writer
        .refresh_scope(None, &edited)
        .expect("edit and addition");
    assert_eq!(second, counts(3, 1, 0));
    assert_matches_rebuild(&incremental, &folder.path().join("edited.db"), &edited);

    // A rename is a removed row and a new one with the same text. The import in d.ts changes too.
    let moved = sources(&[
        ("a.ts", "export function f2() {}"),
        ("c.ts", "export const c = 1;"),
        ("d.ts", IMPORT_D),
        ("package.json", r#"{"type":"commonjs"}"#),
    ]);
    let third = writer
        .refresh_scope(None, &moved)
        .expect("move and import edit");
    assert_eq!(third, counts(1, 3, 1));
    assert_matches_rebuild(&incremental, &folder.path().join("moved.db"), &moved);

    // A deletion.
    let last = sources(&[
        ("a.ts", "export function f2() {}"),
        ("d.ts", IMPORT_D),
        ("package.json", r#"{"type":"commonjs"}"#),
    ]);
    let fourth = writer.refresh_scope(None, &last).expect("a fourth refresh");
    assert_eq!(fourth, counts(0, 3, 1));
    assert_matches_rebuild(&incremental, &folder.path().join("deleted.db"), &last);
}

#[test]
fn a_removed_file_takes_the_semantic_facts_that_it_held() {
    let folder = tempfile::tempdir().expect("a temporary folder");
    let database = folder.path().join("index.db");
    let mut writer = writer_with(
        &database,
        &[
            ("a.ts", "export function f() {}"),
            ("b.ts", "export const g = 1;"),
        ],
    );
    let held = meaning_of(
        "b.ts",
        vec![Basis { file: file("b.ts"), digest: digest("export const g = 1;") }],
    );
    writer.record_meaning(&held).expect("the fact is written");

    writer
        .refresh_scope(None, &sources(&[("a.ts", "export function f() {}")]))
        .expect("the refresh after the deletion");
    let mut reader = reader_of(&database, "/work/app");
    assert_eq!(reader.meaning(&file("b.ts"), "g").expect("a read"), None);
}

#[test]
fn a_semantic_fact_is_fresh_until_a_file_it_rests_on_changes() {
    let basis = vec![
        Basis { file: file("a.ts"), digest: digest("a") },
        Basis { file: file("b.ts"), digest: digest("b") },
    ];
    let row = meaning_of("a.ts", basis);
    let mut current = BTreeMap::from([
        (file("a.ts"), blake3::hash(b"a")),
        (file("b.ts"), blake3::hash(b"b")),
    ]);
    assert!(matches!(freshness(&row, &current), Freshness::Fresh { .. }));

    current.insert(file("b.ts"), blake3::hash(b"b2"));
    assert_eq!(
        freshness(&row, &current),
        Freshness::Stale { snapshot: row.snapshot.clone(), changed: vec![file("b.ts")] }
    );

    current.remove(&file("b.ts"));
    current.insert(file("c.ts"), blake3::hash(b"b"));
    let Freshness::Stale { changed, .. } = freshness(&row, &current) else {
        panic!("a renamed file must make the fact stale");
    };
    assert_eq!(changed, vec![file("b.ts"), file("c.ts")]);
}

#[test]
fn a_fact_round_trips_through_the_database() {
    let folder = tempfile::tempdir().expect("a temporary folder");
    let database = folder.path().join("index.db");
    let mut writer = writer_with(&database, &[("a.ts", "export function f() {}")]);
    let row = meaning_of(
        "a.ts",
        vec![Basis { file: file("a.ts"), digest: digest("export function f() {}") }],
    );
    writer.record_meaning(&row).expect("the fact is written");
    let mut reader = reader_of(&database, "/work/app");
    assert_eq!(
        reader.meaning(&file("a.ts"), "g").expect("a read"),
        Some(row)
    );
}

#[test]
fn a_reader_keeps_its_committed_rows_during_a_refresh() {
    let folder = tempfile::tempdir().expect("a temporary folder");
    let database = folder.path().join("index.db");
    let mut writer = writer_with(&database, &[("a.ts", "export const g = 1;")]);
    let mut reader = reader_of(&database, "/work/app");
    let before = reader.dump().expect("the committed rows");
    let generation = *reader.generation();
    refresh(&mut writer, &[("b.ts", "export const g = 2;")]);

    assert_eq!(reader.dump().expect("the same generation"), before);
    assert_eq!(reader.generation(), &generation);
    let mut reopened = reader_of(&database, "/work/app");
    assert_ne!(reopened.generation(), &generation);
    assert!(reopened.file(&file("a.ts")).expect("old path").is_none());
    let new = reopened
        .file(&file("b.ts"))
        .expect("new path")
        .expect("committed row");
    assert_eq!(
        new.digest,
        blake3::hash(b"export const g = 2;").to_hex().as_str()
    );
}
