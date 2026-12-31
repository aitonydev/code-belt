use super::super::{Locked, make_fixture, wait_for_server_child, with_many_uses, workspace};
use super::support::{ask, interrupted};
use crate::asking::{binary, path_with_tsrs};
use ait_test::{Case, assert_endings_reached};
use code_contract::{Refs, Uses};
use serde_json::Value;
use std::process::Stdio;

#[test]
fn each_ending_of_refs_is_reached() {
    let fixture = make_fixture("typescript");
    let long = make_fixture("typescript");
    with_many_uses(long.path());
    let unreadable = workspace(
        &[
            (
                "src/store.ts",
                "export function lockedTop(): number {\n  return 1;\n}\n",
            ),
            (
                "src/locked/use.ts",
                "import { lockedTop } from '../store';\nexport const got = lockedTop();\n",
            ),
        ],
        true,
    );
    let _locked = Locked::new(unreadable.path().join("src/locked"));
    let unused = "packages/core/src/unused.ts#deadExport";
    assert_endings_reached::<Refs>(
        binary(),
        &[
            Case::with(
                "an unused export",
                ask(fixture.path(), "refs", unused, true),
            ),
            Case::with(
                "a folder that cannot be read",
                ask(unreadable.path(), "refs", "src/store.ts#lockedTop", true),
            ),
            Case::with(
                "a name that the file does not declare",
                ask(
                    fixture.path(),
                    "refs",
                    "packages/core/src/unused.ts#noSuchName",
                    true,
                ),
            ),
            Case::with(
                "no server on the search path",
                ask(fixture.path(), "refs", unused, false),
            ),
            Case::with(
                "an interrupt while the server runs",
                interrupted(long.path(), "refs", "packages/core/src/named.ts#greet"),
            ),
        ],
    );
}

#[test]
fn each_ending_of_uses_is_reached() {
    let fixture = make_fixture("typescript");
    let long = make_fixture("typescript");
    with_many_uses(long.path());
    let unresolved = workspace(
        &[(
            "src/query.ts",
            "export function query() { return missing(); }\n",
        )],
        true,
    );
    let target = "packages/core/src/pipeline.ts#runPipeline";
    assert_endings_reached::<Uses>(
        binary(),
        &[
            Case::with(
                "the keyed pipeline",
                ask(fixture.path(), "uses", target, true),
            ),
            Case::with(
                "an unresolved body identifier",
                ask(unresolved.path(), "uses", "src/query.ts#query", true),
            ),
            Case::with(
                "a name not declared",
                ask(
                    fixture.path(),
                    "uses",
                    "packages/core/src/pipeline.ts#notDeclared",
                    true,
                ),
            ),
            Case::with("no server", ask(fixture.path(), "uses", target, false)),
            Case::with(
                "an interrupt",
                interrupted(
                    long.path(),
                    "uses",
                    "packages/app/src/many-uses.ts#manyUses",
                ),
            ),
        ],
    );
}

#[test]
fn uses_is_asked_again_when_an_input_changes_after_its_initial_snapshot() {
    use std::io::Write as _;
    let root = make_fixture("typescript");
    let child = crate::asking::command()
        .args([
            "uses",
            "packages/core/src/pipeline.ts#runPipeline",
            "--json",
        ])
        .current_dir(root.path())
        .env("PATH", path_with_tsrs())
        .stdout(Stdio::piped())
        .spawn()
        .expect("start uses");
    wait_for_server_child(child.id());
    std::fs::OpenOptions::new()
        .append(true)
        .open(root.path().join("packages/core/src/pipeline.ts"))
        .and_then(|mut file| writeln!(file))
        .expect("change input");
    let output = child.wait_with_output().expect("the question ends");
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let outcome: Value = serde_json::from_slice(&output.stdout).expect("JSON");
    assert_eq!(outcome["kind"], "answered", "{outcome}");
}
