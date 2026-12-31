use serde_json::json;

use super::Advertised;

#[test]
fn definition_lookup_requires_an_advertised_capability() {
    for (answer, expected) in [
        (json!({"definitionProvider": true}), true),
        (json!({"definitionProvider": {}}), true),
        (json!({"definitionProvider": false}), false),
        (json!({"referencesProvider": true}), false),
    ] {
        let advertised: Advertised = serde_json::from_value(answer).expect("a capability answer");
        assert_eq!(advertised.offers_definition(), expected);
    }
}

fn offered(answer: serde_json::Value) -> bool {
    let advertised: Advertised = serde_json::from_value(answer).expect("a capability answer");
    advertised.offers_type_hierarchy()
}

#[test]
fn a_hierarchy_entry_is_offered_when_true_or_an_options_object_and_not_when_false() {
    assert!(offered(json!({ "typeHierarchyProvider": true })));
    assert!(offered(json!({ "typeHierarchyProvider": {} })));
    assert!(!offered(json!({ "typeHierarchyProvider": false })));
}

#[test]
fn an_answer_without_the_entry_and_one_of_other_capabilities_offers_no_hierarchy() {
    assert!(!offered(json!({})));
    assert!(!offered(json!({
        "definitionProvider": true,
        "referencesProvider": true,
        "renameProvider": { "prepareProvider": true },
        "codeActionProvider": { "codeActionKinds": ["quickfix"] },
    })));
}

#[test]
fn code_actions_require_a_true_or_options_capability() {
    for (answer, expected) in [
        (json!({}), false),
        (json!({ "codeActionProvider": false }), false),
        (json!({ "codeActionProvider": true }), true),
        (
            json!({ "codeActionProvider": { "codeActionKinds": ["quickfix"] } }),
            true,
        ),
    ] {
        let advertised: Advertised = serde_json::from_value(answer).expect("a capability answer");
        assert_eq!(advertised.offers_code_actions(), expected);
    }
}

#[test]
fn source_definition_needs_the_experimental_server_capability() {
    for (capability, expected) in [
        (json!({"customSourceDefinitionProvider": true}), true),
        (json!({"customSourceDefinitionProvider": false}), false),
        (json!({"customSourceDefinitionProvider": "true"}), false),
        (json!(null), false),
    ] {
        let offered: Advertised = serde_json::from_value(json!({"experimental":capability})).unwrap();
        assert_eq!(offered.offers_source_definition(), expected);
    }
}

#[test]
fn implementation_navigation_requires_an_advertised_capability() {
    for (answer, expected) in [
        (json!({"implementationProvider": true}), true),
        (
            json!({"implementationProvider": {"workDoneProgress": false}}),
            true,
        ),
        (json!({"implementationProvider": false}), false),
        (json!({"referencesProvider": true}), false),
    ] {
        let advertised: Advertised = serde_json::from_value(answer).expect("a capability answer");
        assert_eq!(advertised.offers_implementation(), expected);
    }
}

#[test]
fn a_file_rename_is_offered_only_by_a_will_rename_registration() {
    for (answer, expected) in [
        (
            json!({"workspace": {"fileOperations": {"willRename": {"filters": []}}}}),
            true,
        ),
        (
            json!({"workspace": {"fileOperations": {"didCreate": {"filters": []}}}}),
            false,
        ),
        (json!({}), false),
    ] {
        let advertised: Advertised = serde_json::from_value(answer).expect("a capability answer");
        assert_eq!(advertised.offers_file_rename(), expected);
    }
}

#[test]
fn pulled_diagnostics_are_offered_only_by_an_options_object_or_true() {
    for (answer, expected) in [
        (
            json!({"diagnosticProvider": {"interFileDependencies": true, "workspaceDiagnostics": false}}),
            true,
        ),
        (json!({"diagnosticProvider": true}), true),
        (json!({"diagnosticProvider": false}), false),
        (json!({"codeActionProvider": true}), false),
    ] {
        let advertised: Advertised = serde_json::from_value(answer).expect("a capability answer");
        assert_eq!(advertised.offers_diagnostics(), expected);
    }
}
