use std::path::Path;

use ait_core::Outcome;
use code_contract::{Find, FindAnswer, SchemaSeverity, Selector, Show, ShowAnswer, ShowOutcome, SymbolName, WorkspacePath};

use crate::{Admission, Code, SessionPolicy};

fn show(root: &Path, file: &str) -> ShowOutcome {
    let code =
        Code::open(&Admission { workspace: root.to_path_buf(), sessions: SessionPolicy::Call }).expect("the admitted fixture");
    code.show(&Show {
        target: Selector::File { file: WorkspacePath::parse(file).expect("the fixture file path") },
        text: None,
        hierarchy: false,
        budget: None,
        after_line: None,
        after_file: None,
        continuation: None,
    })
}

fn schema(root: &Path) {
    std::fs::write(
        root.join("schema.json"),
        r#"{"type":"object","properties":{"total":{"type":"number"}}}"#,
    )
    .expect("write the schema");
}

fn assert_invalid_schema(outcome: ShowOutcome, file: &str, severity: SchemaSeverity) {
    let findings = match outcome {
        Outcome::Answered { value: ShowAnswer::File { validation, .. }, .. } => validation,
        other => panic!("schema validation must answer, got {other:?}"),
    };
    let [finding] = findings.as_slice() else {
        panic!("expected one schema finding, got {findings:?}");
    };
    assert_eq!(finding.severity, severity);
    assert!(
        finding.message.to_ascii_lowercase().contains("number"),
        "{finding:?}"
    );
    assert_eq!(finding.span.file().as_str(), file);
}

#[test]
#[ignore = "requires the pinned vscode-langservers-extracted bundle in CODE_BELT_JSON_SERVER_DIR"]
fn json_show_reports_a_value_that_violates_the_documents_schema() {
    let root = tempfile::tempdir().expect("isolated project");
    schema(root.path());
    let sample = r#"{"$schema":"./schema.json","total":"wrong type"}"#;
    std::fs::write(root.path().join("sample.json"), sample).expect("write the document");
    assert_invalid_schema(
        show(root.path(), "sample.json"),
        "sample.json",
        SchemaSeverity::Warning,
    );
}

#[test]
#[ignore = "requires the pinned yaml-language-server bundle in CODE_BELT_YAML_SERVER_DIR"]
fn yaml_show_reports_a_value_that_violates_the_document_schema() {
    let root = tempfile::tempdir().expect("isolated project");
    schema(root.path());
    let sample = "# yaml-language-server: $schema=./schema.json\ntotal: \"wrong type\"\n";
    std::fs::write(root.path().join("sample.yaml"), sample).expect("write the document");
    assert_invalid_schema(
        show(root.path(), "sample.yaml"),
        "sample.yaml",
        SchemaSeverity::Error,
    );
}

#[test]
#[ignore = "requires both pinned schema-server bundles in their environment variables"]
fn describe_does_not_report_provisioned_schema_servers_as_missing() {
    let missing = crate::missing_servers("show");
    assert!(
        missing
            .iter()
            .all(|server| !server.what.contains("JSON") && !server.what.contains("YAML")),
        "provisioned schema servers must not be described as missing: {missing:?}"
    );
}

#[test]
fn find_returns_json_and_yaml_keys_with_their_source_places() {
    let root = tempfile::tempdir().expect("isolated project");
    std::fs::write(root.path().join("sample.json"), r#"{"total":1}"#).expect("write the JSON document");
    std::fs::write(root.path().join("sample.yaml"), "total: 1\n").expect("write the YAML document");
    let code = Code::open(&Admission { workspace: root.path().to_path_buf(), sessions: SessionPolicy::Call })
        .expect("the admitted fixture");

    let outcome = code.find(
        &Find::Name { name: SymbolName::new(vec!["total".to_owned()]).expect("the key name"), expect: None },
        || false,
    );
    let found = match outcome {
        Outcome::Answered { value: FindAnswer::Names { found }, .. } => found,
        other => panic!("JSON and YAML keys must be found, got {other:?}"),
    };
    assert_eq!(found.len(), 2, "both format documents declare one key");
    assert_eq!(found[0].declaration.span.file().as_str(), "sample.json");
    assert_eq!(found[1].declaration.span.file().as_str(), "sample.yaml");
}

#[test]
#[ignore = "requires CODE_BELT_JSON_SERVER_DIR to be unset"]
fn a_missing_json_server_makes_show_unavailable_with_its_install_command() {
    let root = tempfile::tempdir().expect("isolated project");
    std::fs::write(root.path().join("sample.json"), r#"{"total":1}"#).expect("write the document");
    let Outcome::Unavailable { missing } = show(root.path(), "sample.json") else {
        panic!("show requires the missing JSON server");
    };
    assert_eq!(
        missing.get_it_with,
        "Install the Code Belt Node runtime from the binary release directory with `./code-belt-setup code-node`, or from the Code Belt source root with `cargo run --locked -p ait-release --example code-belt-setup -- code-node`, then npm install --prefix \"$HOME/.cache/code-belt/json\" --ignore-scripts --omit=dev --bin-links=false --save-exact vscode-langservers-extracted@4.10.0, then set CODE_BELT_JSON_SERVER_DIR to that absolute directory"
    );
}

#[test]
#[ignore = "requires CODE_BELT_YAML_SERVER_DIR to be unset"]
fn a_missing_yaml_server_makes_show_unavailable_with_its_install_command() {
    let root = tempfile::tempdir().expect("isolated project");
    std::fs::write(root.path().join("sample.yaml"), "total: 1\n").expect("write the document");
    let Outcome::Unavailable { missing } = show(root.path(), "sample.yaml") else {
        panic!("show requires the missing YAML server");
    };
    assert_eq!(
        missing.get_it_with,
        "Install the Code Belt Node runtime from the binary release directory with `./code-belt-setup code-node`, or from the Code Belt source root with `cargo run --locked -p ait-release --example code-belt-setup -- code-node`, then npm install --prefix \"$HOME/.cache/code-belt/yaml\" --ignore-scripts --omit=dev --bin-links=false --save-exact yaml-language-server@2.0.0, then set CODE_BELT_YAML_SERVER_DIR to that absolute directory"
    );
}
