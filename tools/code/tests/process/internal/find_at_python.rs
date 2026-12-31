use std::num::NonZeroU32;
use std::path::{Path, PathBuf};

use ait_core::Outcome;
use code_contract::{Definition, FindAnswer, FindOutcome, Gap, Position, WorkspacePath};

use super::{Ending, PlaceProvider};
use crate::provider::{BASEDPYRIGHT, Profile, TY};
use crate::{Admission, Code, SessionPolicy};

fn position(line: u32, column: u32) -> Position {
    Position {
        line: NonZeroU32::new(line).expect("a fixture line"),
        column: NonZeroU32::new(column).expect("a fixture column"),
    }
}

fn lookup(root: &Path, profile: &'static Profile) -> Result<FindOutcome, Ending> {
    let code =
        Code::open(&Admission { workspace: root.to_path_buf(), sessions: SessionPolicy::Call }).expect("the admitted fixture");
    let file = WorkspacePath::parse("caller.py").expect("the fixture file path");
    code.find_at_with(
        PlaceProvider::OneCall(profile),
        &file,
        position(3, 10),
        &|| false,
    )
}

fn assert_local_definition(root: &Path) {
    let Ok(Outcome::Answered { value: FindAnswer::Place { definitions }, .. }) = lookup(root, &BASEDPYRIGHT) else {
        panic!("the alias must resolve");
    };
    let [Definition::Workspace { origin, found }] = definitions.as_slice() else {
        panic!("expected a single workspace definition, got {definitions:?}");
    };
    assert_eq!(origin.program.name, "basedpyright-langserver");
    assert_eq!(origin.program.version, "1.40.3");
    let span = &found.declaration.span;
    assert_eq!(span.file().as_str(), "store.py");
    assert_eq!(span.start(), position(1, 5));
    assert_eq!(span.end(), position(1, 10));
}

#[test]
#[ignore = "requires the private pinned basedpyright 1.40.3 program and alias fixture"]
fn the_bound_python_alias_reaches_its_definition() {
    let root = PathBuf::from(std::env::var_os("CODE_BELT_TEST_PYTHON_FIXTURE").expect("the pinned alias fixture"));
    assert_local_definition(&root);
}

#[test]
#[ignore = "requires the private pinned basedpyright 1.40.3 program"]
fn a_missing_configured_environment_still_allows_a_workspace_local_alias() {
    let root = tempfile::tempdir().expect("an isolated project");
    for (file, source) in [
        (
            "caller.py",
            "from store import total as add_one\n\nresult = add_one(2)\n",
        ),
        (
            "store.py",
            "def total(value: int) -> int:\n    return value + 1\n",
        ),
        (
            "pyrightconfig.json",
            r#"{"venvPath":"./nonexistent","venv":"fixture"}"#,
        ),
    ] {
        std::fs::write(root.path().join(file), source).expect("write the project");
    }
    assert_local_definition(root.path());
}

fn unresolved(profile: &'static Profile) -> Gap {
    let root = tempfile::tempdir().expect("an isolated project");
    std::fs::write(
        root.path().join("caller.py"),
        "from missing_admission_control import total as add_one\n\nresult = add_one(2)\n",
    )
    .expect("write the unresolved caller");
    let Ok(Outcome::Incomplete { value: FindAnswer::Place { definitions }, coverage }) = lookup(root.path(), profile) else {
        panic!("the unresolved alias must yield an incomplete answer");
    };
    assert!(definitions.is_empty(), "{definitions:?}");
    let [gap] = coverage.gaps() else {
        panic!("expected one gap, got {:?}", coverage.gaps());
    };
    gap.clone()
}

#[test]
#[ignore = "requires the private pinned basedpyright 1.40.3 program"]
fn an_unresolved_python_alias_leaves_a_gap_when_the_provider_returns_no_definition() {
    assert!(matches!(
        unresolved(&BASEDPYRIGHT),
        Gap::NoVerdict { reason, .. } if reason == "the provider gave no definition for this identifier"
    ));
}

#[test]
#[ignore = "requires the private pinned ty 0.0.113 program as the import-stop control"]
fn a_provider_that_stops_at_a_python_import_leaves_an_import_gap() {
    assert!(matches!(
        unresolved(&TY),
        Gap::DefinitionNotPlaced { reason, .. } if reason == "the provider stopped at a Python import"
    ));
}

#[test]
#[ignore = "requires CODE_BELT_BASEDPYRIGHT_DIR to be unset"]
fn a_missing_basedpyright_is_unavailable() {
    let root = tempfile::tempdir().expect("an isolated project");
    std::fs::write(
        root.path().join("caller.py"),
        "from store import total as add_one\n\nresult = add_one(2)\n",
    )
    .expect("write the caller");
    let Err(Ending::Unavailable(missing)) = lookup(root.path(), &BASEDPYRIGHT) else {
        panic!("the missing executable must be named as unavailable");
    };
    assert_eq!(
        missing.what,
        "the pinned basedpyright 1.40.3 Python language server and Node runtime"
    );
}
