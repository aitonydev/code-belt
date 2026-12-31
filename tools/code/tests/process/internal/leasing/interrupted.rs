use std::cell::Cell;

use ait_core::Outcome;
use code_contract::Refs;

use crate::{Admission, Code, SessionPolicy};

/// A project with one function and one call of it.
fn greeting() -> tempfile::TempDir {
    let root = tempfile::tempdir().expect("a workspace");
    for (path, text) in [
        (
            "tsconfig.json",
            r#"{"compilerOptions":{"strict":true},"include":["src"]}"#,
        ),
        (
            "src/greet.ts",
            "export function greet(): number { return 1; }\n",
        ),
        (
            "src/main.ts",
            "import { greet } from \"./greet\";\nexport const line = greet();\n",
        ),
    ] {
        let file = root.path().join(path);
        std::fs::create_dir_all(file.parent().expect("a folder")).expect("the folder");
        std::fs::write(file, text).expect("the file");
    }
    root
}

/// A server outlives a question that its caller stops, wherever the stop arrives. A server
/// dropped there costs the next question a start and a load.
#[test]
fn a_question_stopped_at_any_point_leaves_its_kept_server() {
    let root = greeting();
    let code = Code::open(&Admission { workspace: root.path().to_path_buf(), sessions: SessionPolicy::Call })
        .expect("the workspace opens");
    let request: Refs = serde_json::from_value(
        serde_json::json!({ "target": { "kind": "symbol", "file": "src/greet.ts", "name": ["greet"] } }),
    )
    .expect("a question");
    let checks = Cell::new(0_u32);
    let whole = code.refs(&request, || {
        checks.set(checks.get() + 1);
        false
    });
    assert!(matches!(whole, Outcome::Answered { .. }), "{whole:?}");
    let kept = code.servers.programs();
    assert_eq!(kept.len(), 1, "the server is kept");

    for last in 0..checks.get().min(60) {
        let left = Cell::new(last);
        let stopped = code.refs(&request, || {
            let now = left.get() == 0;
            left.set(left.get().saturating_sub(1));
            now
        });
        // A later question asks fewer times, so the last stops may come after its answer.
        if matches!(stopped, Outcome::Cancelled {}) {
            assert_eq!(
                code.servers.programs(),
                kept,
                "a stop at check {last} dropped the server"
            );
        }
    }
    assert!(matches!(
        code.refs(&request, || false),
        Outcome::Answered { .. }
    ));
    assert_eq!(
        code.servers.starts(),
        1,
        "one server answered every question"
    );
}
