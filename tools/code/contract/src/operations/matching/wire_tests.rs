//! The wire form of a `match` request and of its pattern, written by hand from the contract. Each
//! case decodes the text that a caller sends, so the admission of the wire is the admission of
//! the constructors.
use serde_json::json;

use super::{CaptureName, Match, Pattern, PatternError, RewriteRule};

fn decode(value: serde_json::Value) -> Result<Match, serde_json::Error> {
    serde_json::from_value(value)
}

#[test]
fn a_request_admits_its_pattern_and_its_scope() {
    let request = decode(json!({
        "pattern": {"language": "rust", "text": "Some($VALUE)"},
        "scope": "src"
    }))
    .expect("a well formed request");
    assert_eq!(request.pattern.text(), "Some($VALUE)");
    assert_eq!(
        request
            .scope
            .as_ref()
            .map(crate::model::WorkspacePath::as_str),
        Some("src")
    );
    assert_eq!(request.pattern.requires(), []);
}

#[test]
fn an_absent_scope_selects_the_whole_workspace() {
    let request = decode(json!({"pattern": {"language": "rust", "text": "$A"}})).expect("a request with no scope");
    assert!(request.scope.is_none());
}

#[test]
fn a_null_scope_selects_the_whole_workspace_as_an_absent_one_does() {
    let request = decode(json!({
        "pattern": {"language": "rust", "text": "$A"},
        "scope": null
    }))
    .expect("a request with a null scope");
    assert!(request.scope.is_none());
}

#[test]
fn a_requirement_names_its_capture_and_its_module() {
    let request = decode(json!({
        "pattern": {
            "language": "rust",
            "text": "$FUNC()",
            "requires": [{"capture": "FUNC", "module": "crate::store"}]
        }
    }))
    .expect("a request with one requirement");
    let [requirement] = request.pattern.requires() else {
        panic!("one requirement, found {:?}", request.pattern.requires());
    };
    assert_eq!(requirement.capture.as_str(), "FUNC");
    assert_eq!(requirement.module.as_str(), "crate::store");
}

#[test]
fn a_null_requirement_list_is_refused_and_not_read_as_none() {
    let decoded = decode(json!({
        "pattern": {"language": "rust", "text": "$A", "requires": null}
    }));
    assert!(decoded.is_err());
}

#[test]
fn an_unknown_field_of_the_request_is_refused() {
    let decoded = decode(json!({"pattern": {"language": "rust", "text": "$A"}, "limit": 3}));
    assert!(decoded.is_err());
}

#[test]
fn a_pattern_with_no_text_is_refused() {
    let decoded = decode(json!({"pattern": {"language": "rust", "text": "  "}}));
    assert!(decoded.is_err());
}

#[test]
fn a_requirement_on_a_name_the_text_does_not_capture_is_refused() {
    let refused = Pattern::new(
        crate::LanguageName::Rust,
        "$FUNC()",
        vec![requirement("OTHER", "crate::store")],
    );
    assert!(matches!(
        refused,
        Err(PatternError::RequirementNotCaptured { capture }) if capture == "OTHER"
    ));
}

#[test]
fn two_requirements_on_one_capture_are_refused() {
    let refused = Pattern::new(
        crate::LanguageName::Rust,
        "$FUNC()",
        vec![
            requirement("FUNC", "crate::store"),
            requirement("FUNC", "crate::other"),
        ],
    );
    assert!(matches!(
        refused,
        Err(PatternError::DuplicateRequirement { capture }) if capture == "FUNC"
    ));
}

#[test]
fn a_capture_name_is_upper_case_letters_digits_and_underscores() {
    assert!(CaptureName::parse("VALUE_2").is_ok());
    assert!(CaptureName::parse("value").is_err());
    assert!(CaptureName::parse("2VALUE").is_err());
    assert!(CaptureName::parse("").is_err());
}

#[test]
fn a_rewrite_may_use_only_the_names_its_pattern_captures() {
    let pattern = Pattern::new(crate::LanguageName::Rust, "Some($VALUE)", Vec::new()).expect("an admitted pattern");
    assert!(RewriteRule::new(pattern.clone(), "Ok($VALUE)".to_owned()).is_ok());
    assert!(matches!(
        RewriteRule::new(pattern, "Ok($OTHER)".to_owned()),
        Err(PatternError::ReplacementUsesUncaptured { capture }) if capture == "OTHER"
    ));
}

#[test]
fn a_rewrite_rule_is_refused_on_the_wire_when_its_replacement_names_an_uncaptured_capture() {
    let decoded: Result<RewriteRule, _> = serde_json::from_value(json!({
        "pattern": {"language": "rust", "text": "Some($VALUE)"},
        "replacement": "Ok($OTHER)"
    }));
    assert!(decoded.is_err());
}

#[test]
fn a_workspace_not_read_refusal_decodes_with_its_reason() {
    let refusal: super::MatchRefusal = serde_json::from_value(json!({
        "kind": "workspace_not_read",
        "reason": "the folder cannot be read"
    }))
    .expect("a refusal of the wire");
    assert_eq!(
        refusal,
        super::MatchRefusal::WorkspaceNotRead { reason: "the folder cannot be read".to_owned() }
    );
}

#[test]
fn a_workspace_not_read_refusal_without_a_reason_is_refused() {
    let decoded: Result<super::MatchRefusal, _> = serde_json::from_value(json!({
        "kind": "workspace_not_read",
        "reason": ""
    }));
    assert!(decoded.is_err());
}

#[test]
fn a_scope_not_read_refusal_decodes_with_its_scope_and_reason() {
    let refusal: super::MatchRefusal = serde_json::from_value(json!({
        "kind": "scope_not_read",
        "scope": "src/missing",
        "reason": "no such folder"
    }))
    .expect("a refusal of the wire");
    match refusal {
        super::MatchRefusal::ScopeNotRead { scope, reason } => {
            assert_eq!(scope.as_str(), "src/missing");
            assert_eq!(reason, "no such folder");
        }
        other => panic!("expected a scope refusal, found {other:?}"),
    }
}

#[test]
fn a_scope_not_read_refusal_with_an_unknown_field_is_refused() {
    let decoded: Result<super::MatchRefusal, _> = serde_json::from_value(json!({
        "kind": "scope_not_read",
        "scope": "src",
        "reason": "no such folder",
        "extra": true
    }));
    assert!(decoded.is_err());
}

fn requirement(capture: &str, module: &str) -> super::CaptureRequirement {
    super::CaptureRequirement {
        capture: CaptureName::parse(capture).expect("a capture name"),
        module: super::ModulePath::parse(module).expect("a module path"),
        declaration: false,
    }
}
