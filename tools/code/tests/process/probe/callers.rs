//! The callers of `probe` other than the command line: `code-belt serve` by the plain method and by
//! `tools/call`, and a Rust caller of the library. Each gives the outcome of the command line.

use code_contract::{Probe, ProbeName, WorkspacePath};
use code_internal::{Admission, Code, SessionPolicy};
use serde_json::{Value, json};

use crate::keys::make_fixture;
use crate::serve::support::Server;

#[test]
fn an_imported_crossing_and_its_missing_source_control_agree_across_callers() {
    let root = make_fixture("probes/cross-file");
    let opened = Code::open(&Admission { workspace: root.path().to_path_buf(), sessions: SessionPolicy::Call })
        .expect("the fixture is a folder");
    let mut server = Server::start(root.path(), &[]);

    for (scope, kind) in [
        ("src/use.ts", "answered"),
        ("src/unresolved.ts", "incomplete"),
    ] {
        let cli = super::answer_of(
            root.path(),
            &["probe", "type-safety", "--scope", scope, "--json"],
        );
        assert_eq!(cli["kind"], kind, "{cli}");
        let rust = opened.probe(
            &Probe {
                expect: None,
                name: ProbeName::TypeSafety,
                scope: Some(WorkspacePath::parse(scope).expect("a workspace path")),
            },
            || false,
        );
        assert_eq!(serde_json::to_value(rust).expect("the wire outcome"), cli);

        let request = json!({ "name": "type-safety", "scope": scope });
        let plain = server.ask("probe", &request);
        let called = server.ask(
            "tools/call",
            &json!({ "name": "probe", "arguments": request }),
        );
        assert_eq!(plain["result"], cli, "{plain}");
        assert_eq!(called["result"]["structuredContent"], cli, "{called}");
        assert_eq!(called["result"]["isError"], false, "{called}");
    }
}

#[test]
fn a_method_name_does_not_prove_runtime_validation_to_any_caller() {
    let root = crate::keys::workspace(
        &[(
            "input.ts",
            "type Config = { port: number };\nconst schema = { parse: (value: unknown) => value };\nexport const config = schema.parse(JSON.parse('{\"port\":\"wrong\"}')) as Config;\n",
        )],
        false,
    );
    let output = crate::asking::code(
        root.path(),
        &["probe", "type-safety", "--scope", "input.ts", "--json"],
    );
    let cli: Value = serde_json::from_slice(&output.stdout).expect("JSON outcome");
    assert_eq!(output.status.code(), Some(2), "{cli}");
    assert_eq!(cli["kind"], "incomplete");
    assert_eq!(cli["value"]["sites"], json!([]));
    assert_eq!(
        cli["coverage"]["gaps"],
        json!([{
            "kind":"unclassified", "file":"input.ts",
            "at":[{"line":3,"column":36}],
            "reason":"the validator call is known only by its method name; runtime validation is not qualified"
        }])
    );
    let opened = Code::open(&Admission { workspace: root.path().to_path_buf(), sessions: SessionPolicy::Call })
        .expect("the fixture is a folder");
    let native = opened.probe(
        &Probe { expect: None, name: ProbeName::TypeSafety, scope: Some(WorkspacePath::parse("input.ts").expect("a source")) },
        || false,
    );
    assert_eq!(serde_json::to_value(native).expect("wire outcome"), cli);
    let mut server = Server::start(root.path(), &[]);
    let request = json!({"name":"type-safety","scope":"input.ts"});
    assert_eq!(server.ask("probe", &request)["result"], cli);
    assert_eq!(
        server.ask(
            "tools/call",
            &json!({
                "name":"probe", "arguments":request
            })
        )["result"]["structuredContent"],
        cli
    );
}
