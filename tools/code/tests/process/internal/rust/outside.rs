//! `unused` on a Rust crate whose trait is implemented for a standard type: the implementations
//! lie outside the workspace, so they are a gap of the declaration and not a refusal.

use ait_core::Outcome;
use code_contract::{Gap, Unused};

use crate::{Admission, Code, SessionPolicy};

const CARGO: &str = "[package]\nname = \"outside\"\nversion = \"0.0.0\"\nedition = \"2021\"\n";
const LIB: &str = "pub type Boxed = Box<dyn std::fmt::Debug + Send>;\n";

#[test]
fn an_implementation_outside_the_workspace_leaves_the_declaration_undecided_and_named() {
    let root = tempfile::tempdir().expect("a temporary folder");
    std::fs::create_dir_all(root.path().join("src")).expect("a folder");
    std::fs::write(root.path().join("Cargo.toml"), CARGO).expect("a manifest");
    std::fs::write(root.path().join("src/lib.rs"), LIB).expect("a source");
    let code = Code::open(&Admission { workspace: root.path().to_path_buf(), sessions: SessionPolicy::Call })
        .expect("the crate is a folder");

    let outcome = code.unused(&Unused { expect: None, scope: None }, || false);

    let Outcome::Incomplete { value, coverage } = outcome else {
        panic!("an implementation outside the workspace is a gap, not a verdict: {outcome:?}");
    };
    assert!(
        value.unused.is_empty(),
        "a declaration with an unexamined implementation is not unused"
    );
    let reasons: Vec<&str> = coverage
        .gaps()
        .iter()
        .filter_map(|gap| match gap {
            Gap::NoVerdict { reason, .. } => Some(reason.as_str()),
            _ => None,
        })
        .collect();
    assert!(
        reasons
            .iter()
            .any(|reason| reason.contains("outside the workspace")),
        "{reasons:?}"
    );
}
