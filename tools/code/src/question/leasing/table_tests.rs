use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use super::{Awaited, State, Step, Table, Want};
use crate::provider::Language;
use crate::question::Ending;

const FIRST: u64 = 101;
const SECOND: u64 = 102;

fn want(root: &'static str, language: Language, question: u64) -> Want<'static> {
    Want {
        root: Path::new(root),
        profile: language.profile(),
        family: None,
        project: None,
        nested: None,
        load_bound: Duration::from_secs(1),
        question,
    }
}

fn typescript(root: &'static str, question: u64) -> Want<'static> {
    want(root, Language::TypeScript, question)
}

/// A table with a server of `want` that its question holds.
fn lent(cap: usize, want: &Want<'_>) -> Table {
    let mut table = Table::new(cap);
    let Ok(Step::Load(id, _)) = table.step(want) else {
        panic!("an empty table loads the server");
    };
    table.set(id, State::Lent(want.question));
    table
}

#[test]
fn questions_wait_for_the_one_load_of_their_server() {
    let mut table = Table::new(4);
    let Ok(Step::Load(_, first)) = table.step(&typescript("/a", FIRST)) else {
        panic!("the first question loads it");
    };
    let Ok(Step::Wait(Awaited::Load(second))) = table.step(&typescript("/a", SECOND)) else {
        panic!("the second waits for that load");
    };
    assert!(Arc::ptr_eq(&first, &second));
}

#[test]
fn a_question_waits_for_a_server_in_use_and_gets_its_own_for_another_folder_or_language() {
    let mut table = lent(4, &typescript("/a", FIRST));
    assert!(matches!(
        table.step(&typescript("/a", SECOND)),
        Ok(Step::Wait(Awaited::Question))
    ));
    for other in [
        typescript("/b", SECOND),
        want("/a", Language::Python, SECOND),
    ] {
        assert!(matches!(table.step(&other), Ok(Step::Load(..))));
    }
}

#[test]
fn a_question_that_holds_a_server_never_waits_for_another_question() {
    let mut table = lent(8, &typescript("/a", FIRST));
    let python = want("/a", Language::Python, SECOND);
    let Ok(Step::Load(id, _)) = table.step(&python) else {
        panic!("the second question loads its server");
    };
    table.set(id, State::Lent(SECOND));
    assert!(
        matches!(table.step(&typescript("/a", SECOND)), Ok(Step::Load(..))),
        "the first question could be waiting for the Python server"
    );
}

#[test]
fn worktrees_of_one_family_wait_for_the_same_server() {
    let family = Some(blake3::hash(b"the same manifests"));
    let mut table = lent(4, &Want { family, ..want("/a", Language::Rust, FIRST) });
    assert!(matches!(
        table.step(&Want { family, ..want("/b", Language::Rust, SECOND) }),
        Ok(Step::Wait(Awaited::Question))
    ));
    let other = Some(blake3::hash(b"other manifests"));
    assert!(matches!(
        table.step(&Want { family: other, ..want("/b", Language::Rust, SECOND) }),
        Ok(Step::Load(..))
    ));
}

#[test]
fn the_root_and_each_nested_cargo_workspace_have_servers_of_their_own() {
    let rust =
        |question, nested: Option<&str>| Want { nested: nested.map(PathBuf::from), ..want("/a", Language::Rust, question) };
    let mut table = lent(8, &rust(FIRST, None));
    let Ok(Step::Load(id, _)) = table.step(&rust(FIRST, Some("fuzz"))) else {
        panic!("the server of the root loads no nested workspace");
    };
    table.set(id, State::Lent(FIRST));
    assert!(matches!(
        table.step(&rust(SECOND, Some("fuzz"))),
        Ok(Step::Wait(Awaited::Question))
    ));
    assert!(matches!(
        table.step(&rust(SECOND, Some("benches"))),
        Ok(Step::Load(..))
    ));
}

#[test]
fn a_full_table_of_servers_in_use_admits_none_and_says_how_many() {
    let mut table = lent(1, &typescript("/a", FIRST));
    let Ok(Step::Wait(Awaited::Place(Ending::Refused(refusal)))) = table.step(&typescript("/b", SECOND)) else {
        panic!("a full table has no place");
    };
    assert!(
        refusal
            .to_string()
            .contains("each of the 1 language servers"),
        "{refusal}"
    );
}

#[test]
fn a_folder_that_is_being_stopped_starts_nothing() {
    let mut table = lent(4, &typescript("/a", FIRST));
    assert_eq!(table.close(Some(Path::new("/a"))), [Path::new("/a")]);
    let python = want("/a", Language::Python, SECOND);
    assert!(matches!(table.step(&python), Err(Ending::Refused(_))));
    assert!(matches!(
        table.step(&typescript("/b", SECOND)),
        Ok(Step::Load(..))
    ));
}
