//! Tests of the places that a record leaves without a verdict, and of a provider that did not load.

use super::*;

#[test]
fn a_place_in_a_comment_that_resolves_to_the_target_is_a_reference_and_in_code_it_is_not() {
    // `/// See [`build`].` in Rust: the compiler resolves the link of the comment to the
    // target, and its list of references leaves the link out.
    let mut link = examined(4, 10, defined("src/store.ts", 1, 17));
    link.occurrence.is_code = false;
    let in_code = examined(6, 3, defined("src/store.ts", 2, 17));
    let result = outcome(vec![("src/user.ts", vec![link, in_code])], Vec::new());
    let Outcome::Incomplete { value, coverage } = result else {
        panic!("a place of code that the list leaves out makes the answer incomplete");
    };
    let references: Vec<String> = value
        .references
        .iter()
        .map(|reference| reference.span.to_string())
        .collect();
    assert_eq!(references, ["src/user.ts:4:10"]);
    assert_eq!(
        coverage.gaps(),
        [Gap::MethodsDisagree { file: file("src/user.ts"), at: vec![position(6, 3)] }]
    );
}

#[test]
fn a_provider_that_had_not_finished_loading_leaves_every_place_in_a_gap() {
    let reason = "rust-analyzer had not finished loading the workspace after 0 ms";
    let not_ready = || Said::NotReady(reason.to_owned());
    // The declaration of the target is no exception: the provider said nothing about it.
    let result = outcome(
        vec![
            (
                "src/store.ts",
                vec![examined(1, 17, not_ready()), examined(2, 17, not_ready())],
            ),
            ("src/user.ts", vec![examined(3, 1, not_ready())]),
        ],
        Vec::new(),
    );
    let Outcome::Incomplete { value, coverage } = result else {
        panic!("a provider that is not ready never gives a complete answer");
    };
    assert!(value.references.is_empty() && value.others.is_empty());
    assert_eq!(coverage.population(), 3);
    assert_eq!(
        coverage.gaps(),
        [
            Gap::ProviderNotReady {
                file: file("src/store.ts"),
                at: vec![position(1, 17), position(2, 17)],
                reason: reason.to_owned(),
            },
            Gap::ProviderNotReady { file: file("src/user.ts"), at: vec![position(3, 1)], reason: reason.to_owned() },
        ]
    );
}

#[test]
fn an_unresolved_import_has_one_gap_for_its_occurrences() {
    let result = outcome(
        vec![(
            "src/user.ts",
            vec![
                examined(4, 2, Said::UnresolvedImport("@fix/core".to_owned())),
                examined(1, 10, Said::UnresolvedImport("@fix/core".to_owned())),
            ],
        )],
        Vec::new(),
    );
    let Outcome::Incomplete { value, coverage } = result else {
        panic!("an unresolved import makes the answer incomplete");
    };
    assert!(value.references.is_empty() && value.others.is_empty());
    assert_eq!(coverage.population(), 2);
    assert_eq!(
        coverage.gaps(),
        [Gap::UnresolvedImport {
            file: file("src/user.ts"),
            at: vec![position(1, 10), position(4, 2)],
            specifier: "@fix/core".to_owned(),
        }]
    );
}

#[test]
fn test_role_candidates_include_unresolved_identifiers_and_documentation_links() {
    let missing = examined(3, 4, Said::Defined(Vec::new()));
    let mut link = examined(4, 2, defined("src/store.ts", 1, 17));
    link.occurrence.is_code = false;
    let other = examined(5, 3, defined("src/other.ts", 1, 17));
    assert!(missing.may_refer());
    assert!(link.may_refer());
    assert!(!other.may_refer());
}

#[test]
fn a_declaration_file_cannot_rule_out_a_javascript_implementation() {
    let mut candidates = BTreeMap::from([
        (
            file("src/importer.ts"),
            vec![examined(1, 3, defined("src/api.d.ts", 1, 1))],
        ),
        (
            file("src/api.d.ts"),
            vec![examined(1, 1, defined("src/api.d.ts", 1, 1))],
        ),
        (
            file("src/other.js"),
            vec![examined(3, 1, defined("src/unrelated.js", 1, 1))],
        ),
    ]);
    let Said::Defined(mut alternatives) = defined("src/other.js", 1, 1) else {
        unreachable!()
    };
    let Said::Defined(types) = defined("src/api.d.mts", 2, 1) else {
        unreachable!()
    };
    alternatives.extend(types);
    let mut comment = examined(4, 1, defined("src/api.d.ts", 1, 1));
    comment.occurrence.is_code = false;
    candidates.insert(
        file("src/run.mjs"),
        vec![
            examined(2, 1, Said::Defined(alternatives)),
            comment,
            examined(5, 1, Said::Listed),
        ],
    );
    Examined::check_runtime_definitions(&file("src/api.ts"), &mut candidates);
    assert!(!candidates[&file("src/importer.ts")][0].may_refer());
    Examined::check_runtime_definitions(&file("src/api.mjs"), &mut candidates);
    let (paths, places): (Vec<_>, Vec<_>) = candidates.into_iter().unzip();
    let result = outcome(
        paths
            .iter()
            .map(WorkspacePath::as_str)
            .zip(places)
            .collect(),
        Vec::new(),
    );
    let Outcome::Incomplete { value, coverage } = result else {
        panic!("runtime binding missing")
    };
    assert_eq!(value.references.len(), 1);
    assert_eq!(value.others.len(), 3);
    assert_eq!(coverage.population(), 6);
    assert_eq!(coverage.gaps().len(), 2);
    assert!(
        coverage
            .gaps()
            .iter()
            .all(|gap| matches!(gap, Gap::NoVerdict { reason, .. } if reason.contains("JavaScript")))
    );
}

/// The provider defines a place by the range from `start` to `end`, as ruby-lsp defines a method by
/// its whole `def`.
fn defined_over(path: &str, start: (u32, u32), end: (u32, u32)) -> Said {
    Said::Defined(vec![Definition {
        file: Some(file(path)),
        place: (start.0 - 1, start.1 - 1),
        span: Span::new(
            file(path),
            position(start.0, start.1),
            position(end.0, end.1),
        )
        .ok(),
    }])
}

#[test]
fn a_definition_whose_range_starts_on_the_name_line_and_holds_the_name_is_the_target() {
    // `before_action :build` resolves to `def build`, whose range starts at `def`.
    let callback = examined(6, 18, defined_over("src/store.ts", (2, 13), (4, 4)));
    let result = outcome(vec![("src/user.ts", vec![callback])], Vec::new());
    let Outcome::Incomplete { coverage, .. } = result else {
        panic!("a place defined as the target and left out of its list is no other symbol");
    };
    assert_eq!(
        coverage.gaps(),
        [Gap::MethodsDisagree { file: file("src/user.ts"), at: vec![position(6, 18)] }]
    );
}

#[test]
fn a_definition_that_only_encloses_the_name_from_an_earlier_line_is_another_symbol() {
    // A block that opens on line 1 after the declaration there and holds the one on line 2.
    let class = examined(6, 18, defined_over("src/store.ts", (1, 20), (9, 4)));
    let result = outcome(vec![("src/user.ts", vec![class])], Vec::new());
    assert!(matches!(result, Outcome::Answered { .. }), "{result:?}");
}

#[test]
fn a_definition_from_the_first_character_of_the_file_names_the_module_not_the_target() {
    // `import { parse } from '@fix/core/parse'`: the path resolves to the whole file, and the
    // target is declared on its first line.
    let path = examined(6, 18, defined_over("src/store.ts", (1, 1), (9, 4)));
    let result = outcome(vec![("src/user.ts", vec![path])], Vec::new());
    assert!(matches!(result, Outcome::Answered { .. }), "{result:?}");
}
