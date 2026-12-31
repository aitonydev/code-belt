use super::manifest::entry_points;

#[test]
fn exports_targets_are_listed_by_package_entry() {
    let found = entry_points(
        br#"{"exports":{".":{"types":"./types/index.d.ts","import":"./dist/index.js"},"./feature":"./src/feature.ts"}}"#,
    )
    .unwrap();
    assert_eq!(
        found,
        [
            (
                ".".to_owned(),
                vec![
                    "./dist/index.js".to_owned(),
                    "./types/index.d.ts".to_owned()
                ]
            ),
            ("./feature".to_owned(), vec!["./src/feature.ts".to_owned()]),
        ]
        .into_iter()
        .collect()
    );
}

#[test]
fn top_level_conditions_are_targets_for_the_root_entry() {
    let found =
        entry_points(br#"{"exports":{"import":"./dist/index.js","require":"./dist/index.cjs","types":"./types/index.d.ts"}}"#)
            .unwrap();
    assert_eq!(
        found,
        [(
            ".".to_owned(),
            vec![
                "./dist/index.cjs".to_owned(),
                "./dist/index.js".to_owned(),
                "./types/index.d.ts".to_owned(),
            ],
        )]
        .into_iter()
        .collect()
    );
}

#[test]
fn absent_exports_uses_main_and_types_and_invalid_targets_fail() {
    assert_eq!(
        entry_points(br#"{"main":"./dist/index.js","types":"./types/index.d.ts"}"#)
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect::<Vec<_>>(),
        ["main", "types"]
    );
    assert!(entry_points(br#"{"exports":{".":null}}"#).is_err());
}
