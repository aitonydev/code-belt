//! `refs` on the Rust fixture while rust-analyzer loads, and once it has loaded.

use std::path::Path;
use std::time::Duration;

use ait_core::Outcome;
use code_contract::{Gap, Refs, RefsSymbolOutcome, Selector, SymbolName, WorkspacePath};

use super::rust_fixture;
use crate::{Admission, Code, LOAD_BOUND, Phases, SessionPolicy};

fn refs(root: &Path, target: &str, load_bound: Duration, stop: &dyn Fn() -> bool) -> RefsSymbolOutcome {
    let (file, name) = target.split_once('#').expect("path#Name");
    let request = Refs {
        expect: None,
        target: Selector::Symbol {
            file: WorkspacePath::parse(file).expect("a path"),
            name: SymbolName::new(name.split('.').map(str::to_owned).collect()).expect("a name"),
            line: None,
        },
        usage: None,
        depth: None,
    };
    let code = Code::open(&Admission { workspace: root.to_path_buf(), sessions: SessionPolicy::Call })
        .expect("the fixture is a folder");
    code.timed(&request, stop, load_bound, &mut Phases::host())
}

#[test]
fn a_server_that_is_still_loading_gives_no_verdict_and_the_answer_says_so() {
    let root = rust_fixture();
    // No wait at all: rust-analyzer cannot have loaded the crate.
    let outcome = refs(root.path(), "src/lib.rs#helper", Duration::ZERO, &|| false);
    let Outcome::Incomplete { value, coverage } = outcome else {
        panic!("a server that is loading never gives a complete answer: {outcome:?}");
    };
    assert!(value.references.is_empty() && value.others.is_empty());
    // `helper` stands at 8:5 (its call), 11:4 (the comment above it is no occurrence of the
    // word) and 12:4. Counted by hand in the fixture.
    let places: Vec<(String, String)> = coverage
        .gaps()
        .iter()
        .map(|gap| match gap {
            Gap::ProviderNotReady { file, at, reason } => (
                format!(
                    "{file} {}",
                    at.iter()
                        .map(ToString::to_string)
                        .collect::<Vec<_>>()
                        .join(" ")
                ),
                reason.clone(),
            ),
            other => panic!("another gap: {other}"),
        })
        .collect();
    assert_eq!(
        places,
        [(
            "src/lib.rs 8:5 12:4".to_owned(),
            "rust-analyzer had not finished loading the workspace after 0 ms".to_owned()
        )]
    );
}

#[test]
fn a_server_that_has_loaded_answers_and_a_stop_while_it_loads_cancels() {
    let root = rust_fixture();
    let outcome = refs(root.path(), "src/lib.rs#helper", LOAD_BOUND, &|| false);
    let Outcome::Answered { value, .. } = outcome else {
        panic!("a loaded server answers: {outcome:?}");
    };
    let references: Vec<String> = value
        .references
        .iter()
        .map(|reference| reference.span.to_string())
        .collect();
    assert_eq!(references, ["src/lib.rs:8:5"]);
    assert_eq!(value.provider.name, "rust-analyzer");
    assert_eq!(value.shown.len(), 1);
    assert_eq!(
        value.shown[0].signature.as_str(),
        "fn helper(side: u32) -> u32"
    );
    assert_eq!(value.shown[0].lines.first.get(), 11);
    assert_eq!(value.shown[0].lines.last.get(), 14);

    let asked = std::cell::Cell::new(0);
    // The caller says stop at its tenth question, which comes while the server loads.
    let stop = || {
        asked.set(asked.get() + 1);
        asked.get() > 10
    };
    let outcome = refs(root.path(), "src/lib.rs#helper", LOAD_BOUND, &stop);
    assert!(matches!(outcome, Outcome::Cancelled {}), "{outcome:?}");
}

/// A build script writes a caller into the build folder, which is outside the workspace.
#[test]
fn a_reference_in_the_output_of_a_build_script_is_named_and_keeps_the_answer_open() {
    let root = tempfile::tempdir().expect("a folder");
    let write = |file: &str, text: &str| {
        let path = root.path().join(file);
        std::fs::create_dir_all(path.parent().expect("a folder")).expect("a folder");
        std::fs::write(path, text).expect("a file");
    };
    write(
        "Cargo.toml",
        "[package]\nname = \"written\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
    );
    write(
        "build.rs",
        "fn main() {\n    let out = std::env::var(\"OUT_DIR\").unwrap();\n    \
         std::fs::write(format!(\"{out}/table.rs\"), \"pub fn made() -> u32 { crate::helper() }\\n\").unwrap();\n}\n",
    );
    write(
        "src/lib.rs",
        "mod table {\n    include!(concat!(env!(\"OUT_DIR\"), \"/table.rs\"));\n}\n\
         pub use table::made;\nfn helper() -> u32 {\n    1\n}\n",
    );
    let outcome = refs(root.path(), "src/lib.rs#helper", LOAD_BOUND, &|| false);
    let Outcome::Incomplete { value, coverage } = outcome else {
        panic!("generated code calls it, so the answer is not complete: {outcome:?}");
    };
    assert_eq!(value.references, Vec::new());
    let [Gap::NoVerdict { file, at, reason, .. }] = coverage.gaps() else {
        panic!("one gap: {:?}", coverage.gaps());
    };
    assert_eq!(
        (file.as_str(), at[0].to_string().as_str()),
        ("src/lib.rs", "5:4")
    );
    assert!(reason.contains("table.rs:1"), "{reason}");
}
