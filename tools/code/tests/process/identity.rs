//! The contract identity that the SDK and the executable agree on. A request made against
//! another contract is refused before any work, and the SDK carries the generated identity.

use std::io::Write;
use std::process::Stdio;

use serde_json::Value;

use crate::asking;

const REQUEST: &[u8] = br#"{"target":{"kind":"symbol","file":"src/a.ts","name":["a"]}}"#;

/// The identity that the contract generator wrote for the operations of Code Belt.
fn generated_identity() -> String {
    let path = asking::workspace_root().join("tools/code/contract/generated/operations.json");
    let operations: Value = serde_json::from_str(&std::fs::read_to_string(path).expect("the generated operations"))
        .expect("operations.json is JSON");
    operations["identity"]
        .as_str()
        .expect("a generated identity")
        .to_owned()
}

/// One `refs` request on standard input, with the given identity, in an empty workspace.
fn refs_with(identity: &str, workspace: &std::path::Path) -> (i32, Value) {
    let mut child = asking::command()
        .args([
            "refs",
            "--request",
            "-",
            "--json",
            "--contract",
            identity,
            "--workspace",
        ])
        .arg(workspace)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("start code");
    // A refusal may end the process before it reads the request, which closes the pipe.
    if let Err(error) = child.stdin.take().expect("piped stdin").write_all(REQUEST) {
        assert_eq!(
            error.kind(),
            std::io::ErrorKind::BrokenPipe,
            "write the request: {error}"
        );
    }
    let output = child.wait_with_output().expect("code ends");
    let reply = serde_json::from_slice(&output.stdout).expect("a JSON reply");
    (output.status.code().expect("an exit code"), reply)
}

#[test]
fn another_contract_is_refused_before_any_work() {
    let identity = generated_identity();
    let workspace = tempfile::tempdir().expect("an empty workspace");
    let (exit, reply) = refs_with("ait.contract/0:old", workspace.path());
    assert_eq!(exit, 64, "a contract mismatch ends 64: {reply}");
    assert_eq!(reply["result"]["reason"], "contract_mismatch");
    assert_eq!(
        reply["contract"], identity,
        "the refusal names its own identity"
    );
    assert_eq!(
        std::fs::read_dir(workspace.path()).expect("list").count(),
        0,
        "a refused request touches nothing"
    );
}

#[test]
fn the_generated_identity_is_not_refused() {
    let workspace = tempfile::tempdir().expect("an empty workspace");
    let (_, reply) = refs_with(&generated_identity(), workspace.path());
    assert_ne!(
        reply["result"]["reason"], "contract_mismatch",
        "the control: the same request with the right identity passes the check: {reply}"
    );
}

#[test]
fn the_sdk_carries_the_generated_identity() {
    let source = asking::workspace_root().join("sdk/generated/code/rpc.ts");
    let source = std::fs::read_to_string(source).expect("the SDK source");
    let declaration = format!("identity: \"{}\",", generated_identity());
    assert!(
        source.contains(&declaration),
        "the SDK identity differs from the generated one; regenerate the contract and update the SDK"
    );
}
