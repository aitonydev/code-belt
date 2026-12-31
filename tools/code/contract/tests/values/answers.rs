use super::answer_fixtures::{answer, answer_on_the_wire, gaps};
use super::support::assert_wire;
use ait_core::Outcome;
use code_contract::{Gap, RefsSymbolOutcome, Refusal};
use serde_json::{Value, json};

#[test]
fn a_complete_answer_has_this_form_on_the_wire_and_no_place_for_a_gap() {
    let outcome: RefsSymbolOutcome = Outcome::settle(answer(), 6, Vec::new());
    let wire = json!({
        "kind": "answered",
        "value": answer_on_the_wire(),
        "coverage": { "population": 6 },
    });
    assert_wire(&outcome, wire);
}

#[test]
fn an_answer_with_a_gap_is_incomplete_and_each_gap_has_this_form_on_the_wire() {
    let words: Vec<String> = gaps().iter().map(Gap::to_string).collect();
    assert_eq!(
        words,
        [
            "packages/app/src/locked.ts could not be read: Permission denied (os error 13)",
            "the folder packages/app/src/locked could not be read: Permission denied (os error 13)",
            "scripts/seed.ts has no verdict at 1:10, 4:32: the request timed out",
            "in packages/app/src/use-lazy.ts the list of references and the verdict disagree at 3:11",
            "src/lib.rs was not asked about at 8:5: rust-analyzer had not finished loading the workspace after 300000 ms",
        ]
    );
    let outcome: RefsSymbolOutcome = Outcome::settle(answer(), 9, gaps());
    let wire = json!({
        "kind": "incomplete",
        "value": answer_on_the_wire(),
        "coverage": {
            "population": 9,
            "gaps": [
                {
                    "kind": "unreadable_file",
                    "file": "packages/app/src/locked.ts",
                    "reason": "Permission denied (os error 13)",
                },
                {
                    "kind": "unreadable_folder",
                    "folder": "packages/app/src/locked",
                    "reason": "Permission denied (os error 13)",
                },
                {
                    "kind": "no_verdict",
                    "file": "scripts/seed.ts",
                    "at": [{ "line": 1, "column": 10 }, { "line": 4, "column": 32 }],
                    "reason": "the request timed out",
                },
                {
                    "kind": "methods_disagree",
                    "file": "packages/app/src/use-lazy.ts",
                    "at": [{ "line": 3, "column": 11 }],
                },
                {
                    "kind": "provider_not_ready",
                    "file": "src/lib.rs",
                    "at": [{ "line": 8, "column": 5 }],
                    "reason": "rust-analyzer had not finished loading the workspace after 300000 ms",
                },
            ],
        },
    });
    assert_wire(&outcome, wire);
}

#[test]
fn missing_targets_keep_their_typed_wire_and_uncertainty_keeps_its_old_shape() {
    let mut wire = json!({"kind":"no_verdict","file":"doc.md","at":[],"reason":"missing"});
    let unknown: Gap = serde_json::from_value(wire.clone()).expect("legacy gap");
    wire["missingTarget"] = Value::Null;
    assert_eq!(
        serde_json::from_value::<Gap>(wire.clone()).expect("null gap"),
        unknown
    );
    wire.as_object_mut().expect("gap").remove("missingTarget");
    assert_wire(&unknown, wire.clone());
    for target in [
        json!({"kind":"file","file":"gone.md"}),
        json!({"kind":"anchor","file":"guide.md","anchor":"setup"}),
        json!({"kind":"sql_table","file":"migration.sql","name":"people"}),
        json!({"kind":"sql_column","file":"migration.sql","table":"people","name":"id"}),
    ] {
        wire["missingTarget"] = target.clone();
        let gap: Gap = serde_json::from_value(wire.clone()).expect("typed missing target");
        assert_wire(&gap, wire.clone());
        let refusal = json!({"kind":"format_target_missing","target":target});
        assert_wire(
            &serde_json::from_value::<Refusal>(refusal.clone()).expect("typed refusal"),
            refusal,
        );
    }
    for target in [
        json!({"kind":"anchor","file":"../outside.md","anchor":"setup"}),
        json!({"kind":"sql_table","file":"migration.sql","name":""}),
        json!({"kind":"file","file":"gone.md","extra":true}),
    ] {
        wire["missingTarget"] = target;
        assert!(serde_json::from_value::<Gap>(wire.clone()).is_err());
    }
}
