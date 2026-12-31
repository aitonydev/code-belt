//! The gap that `uses` gives while rust-analyzer loads the workspace.

use std::time::Duration;

use ait_core::Outcome;
use code_contract::{Gap, Selector, SymbolName, WorkspacePath};

use super::rust_fixture;
use crate::{Admission, Code, SessionPolicy};

#[test]
fn rust_uses_while_the_server_loads_lists_nothing_and_the_answer_is_incomplete() {
    use code_contract::Uses;
    let root = rust_fixture();
    let code = Code::open(&Admission { workspace: root.path().to_path_buf(), sessions: SessionPolicy::Call }).expect("fixture");
    let request = Uses {
        expect: None,
        target: Selector::Symbol {
            file: WorkspacePath::parse("src/lib.rs").expect("file"),
            name: SymbolName::new(vec!["total".to_owned()]).expect("name"),
            line: None,
        },
        usage: None,
        depth: None,
    };
    let outcome = code
        .uses_within(&request, Duration::ZERO, &|| false)
        .unwrap_or_else(|_| panic!("a loading server is a gap"));
    let Outcome::Incomplete { value, coverage } = outcome else {
        panic!("a server that is loading never gives a complete answer: {outcome:?}");
    };
    assert!(value.uses.is_empty() && value.not_references.is_empty());
    assert_eq!(
        coverage.gaps(),
        [Gap::ProviderNotReady {
            file: WorkspacePath::parse("src/lib.rs").expect("file"),
            at: Vec::new(),
            reason: "rust-analyzer had not finished loading the workspace after 0 ms".to_owned(),
        }]
    );
}
