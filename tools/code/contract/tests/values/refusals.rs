use super::answer_fixtures::{answer, answer_on_the_wire};
use super::fixtures::declaration_of_greet;
use super::support::{assert_wire, name, path, span};
use code_contract::{RefsAnswer, RefsSymbolOutcome, Refusal, Verdict};
use serde_json::{Value, json};

#[test]
fn each_refusal_has_this_form_on_the_wire_and_these_words() {
    let cases = [
        Refusal::WorkspaceNotRead { reason: "No such file or directory (os error 2)".to_owned() },
        Refusal::TargetFileNotRead { file: path("src/gone.ts"), reason: "No such file or directory (os error 2)".to_owned() },
        Refusal::SymbolNotFound { file: path("src/mail.ts"), name: name(&["Mailer", "sendAll"]) },
        Refusal::TargetAmbiguous {
            declarations: vec![
                span("src/mail.ts", 4, 10, 4),
                span("src/mail.ts", 19, 12, 4),
            ],
        },
        Refusal::NoProviderForFile { file: path("styles/site.css") },
        Refusal::SnapshotChanged { file: path("src/mail.ts") },
        Refusal::ProviderFailed {
            stage: code_contract::ProviderStage::Request,
            detail: "the server exited with status 1".to_owned(),
        },
    ];
    let expected: Vec<(Value, String)> =
        serde_json::from_str(include_str!("../../../tests/fixtures/refusals-wire.json")).unwrap();
    assert_eq!(cases.len(), expected.len());
    for (refusal, (wire, words)) in cases.into_iter().zip(expected) {
        assert_eq!(refusal.to_string(), words);
        assert_wire(
            &RefsSymbolOutcome::Refused { refusal },
            json!({ "kind": "refused", "refusal": wire }),
        );
    }
}

#[test]
fn nothing_depends_on_a_symbol_with_no_reference_and_no_related_declaration() {
    let related = |answer: &RefsAnswer| -> Vec<String> {
        answer
            .related_declarations()
            .map(|other| other.span.to_string())
            .collect()
    };
    // Two references and one related declaration.
    let mut answer = answer();
    assert_eq!(related(&answer), ["packages/app/src/polite.ts:4:3"]);
    assert!(!answer.nothing_depends_on_the_symbol());
    // No reference, and the method of another class is still tied to the symbol.
    answer.references.clear();
    assert!(!answer.nothing_depends_on_the_symbol());
    // Another symbol with the same name, a comment and the declaration itself are no ties.
    answer
        .others
        .retain(|other| other.verdict != Verdict::RelatedDeclaration {});
    assert_eq!(answer.others.len(), 3);
    assert_eq!(related(&answer), Vec::<String>::new());
    assert!(answer.nothing_depends_on_the_symbol());
    answer.implementations.push(declaration_of_greet());
    assert!(!answer.nothing_depends_on_the_symbol());
}

#[test]
fn a_verdict_and_an_answer_refuse_a_field_that_the_contract_does_not_name() {
    for wire in [
        json!({ "kind": "not_code", "why": "a comment" }),
        json!({ "kind": "declaration", "declaredAt": null }),
        json!({ "kind": "related_declaration", "declaredAt": null }),
        json!({ "kind": "reference" }),
    ] {
        assert!(
            serde_json::from_value::<Verdict>(wire.clone()).is_err(),
            "{wire} was read as a verdict"
        );
    }
    // A part that is left out and a part that is null read the same.
    for wire in [
        json!({ "kind": "other_symbol", "declaredAt": null }),
        json!({ "kind": "other_symbol" }),
    ] {
        assert_eq!(
            serde_json::from_value::<Verdict>(wire).expect("another symbol that is declared outside the workspace"),
            Verdict::OtherSymbol { declared_at: None }
        );
    }
    let mut with_a_count = answer_on_the_wire();
    with_a_count["referenceCount"] = json!(2);
    assert!(serde_json::from_value::<RefsAnswer>(with_a_count).is_err());
}
