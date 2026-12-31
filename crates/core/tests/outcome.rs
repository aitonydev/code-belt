//! The outcome of an operation call: who chooses its kind, and what its wire form can hold.
use ait_core::{Missing, Outcome, OutcomeKind, Partial, Whole};
use serde_json::{Value, json};

/// A tool's own types, as small as they can be: an answer, one evidence gap, a refusal.
type Call = Outcome<Vec<String>, String, String>;

#[expect(
    clippy::expect_used,
    reason = "a helper of a test states what it expects with a panic, which clippy.toml allows in a test function"
)]
fn text(outcome: &Call) -> Value {
    serde_json::to_value(outcome).expect("an outcome is JSON")
}

#[test]
fn an_answer_with_no_gap_settles_as_answered() {
    let outcome = Call::settle(vec!["a".to_owned()], 3, vec![]);
    assert_eq!(outcome.kind(), OutcomeKind::Answered);
    assert_eq!(
        text(&outcome),
        json!({ "kind": "answered", "value": ["a"], "coverage": { "population": 3 } })
    );
}

#[test]
fn an_answer_with_a_gap_settles_as_incomplete_and_never_as_answered() {
    let outcome = Call::settle(vec!["a".to_owned()], 3, vec!["b.ts: unreadable".to_owned()]);
    assert_eq!(outcome.kind(), OutcomeKind::Incomplete);
    assert_eq!(
        text(&outcome),
        json!({
            "kind": "incomplete",
            "value": ["a"],
            "coverage": { "population": 3, "gaps": ["b.ts: unreadable"] }
        })
    );
    let Outcome::Incomplete { coverage, .. } = outcome else {
        panic!("an answer with a gap is incomplete");
    };
    assert_eq!(coverage.population(), 3);
    assert_eq!(coverage.gaps(), ["b.ts: unreadable".to_owned()]);
}

#[test]
fn an_empty_answer_with_no_gap_is_a_complete_answer() {
    let outcome = Call::settle(vec![], 0, vec![]);
    assert_eq!(
        text(&outcome),
        json!({ "kind": "answered", "value": [], "coverage": { "population": 0 } })
    );
}

#[test]
fn every_kind_goes_out_and_comes_back_as_the_same_value() {
    let outcomes = [
        Call::settle(vec!["a".to_owned()], 1, vec![]),
        Call::settle(vec![], 2, vec!["gap".to_owned()]),
        Call::Refused { refusal: "ambiguous".to_owned() },
        Call::Unavailable {
            missing: Missing { what: "the language server tsrs".to_owned(), get_it_with: "mise use npm:tsrs".to_owned() },
        },
        Call::Cancelled {},
    ];
    let kinds: Vec<&str> = outcomes
        .iter()
        .map(|outcome| outcome.kind().as_str())
        .collect();
    assert_eq!(
        kinds,
        [
            "answered",
            "incomplete",
            "refused",
            "unavailable",
            "cancelled"
        ]
    );
    for outcome in outcomes {
        let wire = text(&outcome);
        assert_eq!(wire["kind"], outcome.kind().as_str());
        let back: Call = serde_json::from_value(wire).expect("our own JSON reads back");
        assert_eq!(back, outcome);
    }
}

#[test]
fn the_wire_form_of_unavailable_names_the_command_in_camel_case() {
    let outcome =
        Call::Unavailable { missing: Missing { what: "tsrs".to_owned(), get_it_with: "mise use npm:tsrs".to_owned() } };
    assert_eq!(
        text(&outcome),
        json!({ "kind": "unavailable", "missing": { "what": "tsrs", "getItWith": "mise use npm:tsrs" } })
    );
}

#[test]
fn the_wire_refuses_an_outcome_that_no_tool_could_have_settled() {
    let refused = [
        (
            "an incomplete outcome with no gap",
            json!({ "kind": "incomplete", "value": [], "coverage": { "population": 3, "gaps": [] } }),
        ),
        (
            "an answered outcome that carries gaps",
            json!({ "kind": "answered", "value": [], "coverage": { "population": 3, "gaps": ["x"] } }),
        ),
        (
            "an answered outcome with no coverage",
            json!({ "kind": "answered", "value": [] }),
        ),
        (
            "an unknown field beside the kind",
            json!({ "kind": "cancelled", "why": "bored" }),
        ),
        ("an unknown kind", json!({ "kind": "finished" })),
        ("a refusal with no reason", json!({ "kind": "refused" })),
    ];
    for (name, wire) in refused {
        let read: Result<Call, _> = serde_json::from_value(wire);
        assert!(read.is_err(), "{name} must be refused");
    }
}

#[test]
fn the_schema_of_an_outcome_has_one_branch_for_each_kind() {
    #[derive(serde::Deserialize, specta::Type)]
    struct Probe {}
    impl ait_core::Operation for Probe {
        const KEY: &'static str = "probe";
        const COMMAND: &'static str = "probe probe";
        const QUESTION: &'static str = "Probe all outcomes.";
        const PROPERTIES: ait_core::Properties = ait_core::Properties::READ;
        const ENDINGS: &'static [OutcomeKind] = &OutcomeKind::ALL;
        type Answer = Vec<String>;
        type Gap = String;
        type Refusal = String;
    }
    let contract = ait_core::ContractBuilder::new("probe", "Probe", "probe-contract").op::<Probe>();
    let files = contract.projections().unwrap();
    let document: Value = serde_json::from_str(
        &files
            .iter()
            .find(|(p, _)| *p == "output/schema.json")
            .unwrap()
            .1,
    )
    .unwrap();
    let schema = &document["$defs"]["ProbeOutcome"];
    let branches = ait_test::schema_shape(&document, "ProbeOutcome")["anyOf"]
        .as_array()
        .expect("an outcome is one of its kinds");
    let mut kinds: Vec<&str> = branches
        .iter()
        .map(|branch| {
            branch["properties"]["kind"]["const"]
                .as_str()
                .expect("each branch names its kind as a constant")
        })
        .collect();
    kinds.sort_unstable();
    let mut expected: Vec<&str> = OutcomeKind::ALL.iter().map(|kind| kind.as_str()).collect();
    expected.sort_unstable();
    assert_eq!(kinds, expected);

    let text = schema.to_string();
    assert!(
        text.contains(r#""minItems":1"#),
        "the schema says that an incomplete outcome names at least one gap: {text}"
    );
}

#[test]
fn whole_and_partial_are_distinct_types() {
    let whole = Whole { population: 2 };
    assert_eq!(
        serde_json::to_value(whole).expect("json"),
        json!({ "population": 2 })
    );
    let partial: Result<Partial<String>, _> = serde_json::from_value(json!({ "population": 2, "gaps": [] }));
    assert!(partial.is_err());
}
