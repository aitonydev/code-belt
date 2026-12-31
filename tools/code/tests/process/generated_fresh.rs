//! The two registered CLI caller paths report the same typed missing evidence.

use std::fs;
use std::io::Write as _;
use std::path::Path;
use std::process::{Command, Stdio};

use ait_core::Outcome;
use code_contract::{GeneratedEvidenceReason, ProbeGap, ProbeOutcome};
use serde_json::{Value, json};

const OUTPUT: &str = "convex/_generated/api.d.ts";
const SOURCE: &str = include_str!("../fixtures/probes/convex-module-map/convex/_generated/api.d.ts");

#[test]
fn generated_fresh_options_and_request_preserve_bytes_and_name_the_missing_checker() {
    let workspace = tempfile::tempdir().unwrap();
    let config = tempfile::tempdir().unwrap();
    let root = workspace.path();
    fs::write(
        root.join("package.json"),
        r#"{"dependencies":{"convex":"1.45.0"}}"#,
    )
    .unwrap();
    fs::write(root.join("convex.json"), r#"{"functions":"convex/"}"#).unwrap();
    fs::create_dir_all(root.join("convex/_generated")).unwrap();
    fs::write(root.join(OUTPUT), SOURCE).unwrap();

    let options = command(root, config.path())
        .args(["generated-fresh", "--scope", "convex"])
        .output()
        .unwrap();
    assert_eq!(options.status.code(), Some(2));
    let expected: Value = serde_json::from_slice(&options.stdout).unwrap();
    assert_missing(&expected);

    let mut child = command(root, config.path())
        .args(["--request", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    writeln!(
        child.stdin.take().unwrap(),
        "{}",
        json!({ "name": "generated-fresh", "scope": "convex" })
    )
    .unwrap();
    let requested = child.wait_with_output().unwrap();
    assert_eq!(requested.status.code(), Some(2));
    assert_eq!(
        serde_json::from_slice::<Value>(&requested.stdout).unwrap(),
        expected
    );
    assert_eq!(fs::read(root.join(OUTPUT)).unwrap(), SOURCE.as_bytes());
}

fn command(root: &Path, config: &Path) -> Command {
    let mut command = crate::asking::command();
    command
        .arg("probe")
        .args(["--json", "--workspace"])
        .arg(root)
        .env("XDG_CONFIG_HOME", config);
    command
}

fn assert_missing(answer: &Value) {
    let decoded: ProbeOutcome = serde_json::from_value(answer.clone()).expect("a typed Probe outcome");
    let (value, coverage) = match decoded {
        Outcome::Incomplete { value, coverage } => Some((value, coverage)),
        _ => None,
    }
    .expect("incomplete generated evidence");
    assert_eq!(coverage.population(), 1);
    assert_eq!(value.examined[0].as_str(), OUTPUT);
    let no_sites: [code_contract::ProbeSite; 0] = [];
    assert_eq!(value.sites, no_sites);
    assert!(matches!(
        coverage.gaps(),
        [ProbeGap::GeneratedEvidence { artifact: Some(output), reason: GeneratedEvidenceReason::ObservationMissing, .. }]
            if output.as_str() == OUTPUT
    ));
}
