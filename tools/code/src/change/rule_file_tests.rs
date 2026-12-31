use std::path::Path;

use super::Rules;
use crate::pattern::{Grammar, Structure};
use code_contract::WorkspacePath;
use std::collections::BTreeMap;

#[test]
fn native_rule_constraints_and_file_filters_are_preserved() {
    let rules = Rules::read("id: replace-call\nlanguage: TypeScript\nfiles: ['src/**']\nignores: ['src/held.ts']\nrule:\n  pattern: foo($X)\nconstraints:\n  X:\n    regex: '^allowed$'\nfix: bar($X)\n").unwrap_or_else(|_| panic!("a native rule"));
    let texts = BTreeMap::from([(
        WorkspacePath::parse("src/main.ts").expect("a file"),
        "foo(allowed); foo(other);".to_owned(),
    )]);
    let scanned = rules
        .scan(0, &texts, Vec::new(), &|| false)
        .unwrap_or_else(|_| panic!("a native scan"));
    assert_eq!(scanned.edits.values().map(Vec::len).sum::<usize>(), 1);
    assert_eq!(
        rules
            .for_file(0, Path::new("src/held.ts"), Structure(Grammar::TypeScript))
            .unwrap_or_else(|_| panic!("excluded file"))
            .len(),
        0
    );
    assert_eq!(
        rules
            .for_file(
                0,
                Path::new("vendor/main.ts"),
                Structure(Grammar::TypeScript)
            )
            .unwrap_or_else(|_| panic!("outside included files"))
            .len(),
        0
    );
}

#[test]
fn unknown_rule_fields_and_ambiguous_fixes_are_refused() {
    for yaml in [
        "language: Rust\nrule: {pattern: foo($X)}\nfix: bar($X)\nunknown: true",
        "language: Rust\nrule: {pattern: foo($X)}",
        "language: Rust\nrule: {pattern: foo($X)}\nfix: [{template: bar($X), title: one}, {template: baz($X), title: two}]",
        "language: not-a-language\nrule: {pattern: foo($X)}\nfix: bar($X)",
    ] {
        assert!(
            matches!(
                Rules::read(yaml),
                Err(crate::Ending::Refused(
                    code_contract::Refusal::ChangeRefused { why: code_contract::ChangeRefusal::PatternNotAdmitted { .. } }
                ))
            ),
            "{yaml}"
        );
    }
}

#[test]
fn disabled_rules_keep_their_order_without_supplying_a_fix() {
    let rules = Rules::read("id: disabled\nlanguage: Rust\nseverity: off\nrule: {pattern: foo($X)}\n---\nid: enabled\nlanguage: Rust\nrule: {pattern: bar($X)}\nfix: baz($X)").unwrap_or_else(|_| panic!("ordered rules"));
    assert_eq!(rules.labels, ["disabled", "enabled"]);
    assert_eq!(
        rules
            .for_file(0, Path::new("src/main.rs"), Structure(Grammar::Rust))
            .unwrap_or_else(|_| panic!("disabled rules"))
            .len(),
        0
    );
    assert_eq!(
        rules
            .for_file(1, Path::new("src/main.rs"), Structure(Grammar::Rust))
            .unwrap_or_else(|_| panic!("enabled rule"))
            .len(),
        1
    );
}
