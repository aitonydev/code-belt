//! `find` against the section `find` of the key of the TypeScript construct fixture. Of the
//! tier process: it walks a folder of files on disk. The key was written by hand from
//! the markers of the sources. The fixture is only read, never changed.
use std::collections::BTreeSet;

use ait_core::Outcome;
use code_contract::{Find, FindAnswer, Found, Gap, SymbolName};
use serde_json::Value;

use super::{Admission, Code, SessionPolicy};

#[path = "find_at.rs"]
mod at;

fn fixture() -> std::path::PathBuf {
    std::path::PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").expect("cargo runs this test"))
        .join("tests/fixtures/typescript")
}

fn fixture_workspace() -> tempfile::TempDir {
    let source = fixture();
    let root = tempfile::tempdir().expect("the fixture workspace");
    let files = crate::workspace::entries(&source)
        .into_iter()
        .map(|entry| entry.expect("walk the fixture"))
        .filter(|entry| entry.file_type().is_some_and(|kind| kind.is_file()))
        .filter(|entry| {
            !["key.json", "spec.json"]
                .iter()
                .any(|name| entry.file_name() == *name)
        });
    for entry in files {
        let relative = entry
            .path()
            .strip_prefix(&source)
            .expect("inside the fixture");
        let target = root.path().join(relative);
        std::fs::create_dir_all(target.parent().expect("the file's folder")).expect("copy the folder");
        std::fs::copy(entry.path(), target).expect("copy source");
    }
    root
}

fn find(code: &Code, name: &str) -> code_contract::FindOutcome {
    let request =
        Find::Name { expect: None, name: SymbolName::new(name.split('.').map(str::to_owned).collect()).expect("a name") };
    code.find(&request, || false)
}

/// The declarations of a name answer. A name request answers nothing else.
fn found(value: &FindAnswer) -> &[Found] {
    let FindAnswer::Names { found } = value else {
        panic!("a name request answers names")
    };
    found
}

/// Each name of the key is declared in exactly the files that the key lists. A declaration
/// inside the body of a function is local, so it is not among them.
#[test]
fn find_gives_the_files_of_each_name_that_the_key_lists() {
    let key: Value =
        serde_json::from_str(&std::fs::read_to_string(fixture().join("key.json")).expect("the key")).expect("JSON");
    let workspace = fixture_workspace();
    let code = Code::open(&Admission { workspace: workspace.path().to_path_buf(), sessions: SessionPolicy::Call })
        .expect("the fixture is a folder");
    let mut checked = 0;
    for (name, files) in key["find"].as_object().expect("the section find") {
        if name == "about" {
            continue;
        }
        let Outcome::Answered { value, .. } = find(&code, name) else {
            panic!("{name}: not answered");
        };
        let got: BTreeSet<&str> = found(&value)
            .iter()
            .map(|found| found.declaration.span.file().as_str())
            .collect();
        let wanted: BTreeSet<&str> = files
            .as_array()
            .expect("a list")
            .iter()
            .map(|file| file.as_str().expect("a path"))
            .collect();
        assert_eq!(got, wanted, "{name}");
        checked += 1;
    }
    assert_eq!(checked, 6, "the section find holds six names");
}

/// A name with a holder finds the member, and a file that spells the name and cannot be parsed
/// is an evidence gap: the outcome is incomplete, never an answer that looks whole.
#[test]
fn find_names_its_holders_and_a_file_it_cannot_parse_is_a_gap() {
    let workspace = fixture_workspace();
    let code = Code::open(&Admission { workspace: workspace.path().to_path_buf(), sessions: SessionPolicy::Call })
        .expect("the fixture is a folder");
    let Outcome::Answered { value, .. } = find(&code, "Counter.count") else {
        panic!("Counter.count: not answered");
    };
    let names: Vec<String> = found(&value)
        .iter()
        .map(|found| found.name.to_string())
        .collect();
    assert_eq!(names, ["Counter.count"]);
    assert_eq!(found(&value)[0].declaration.span.start().line.get(), 2);

    let scratch = tempfile::tempdir().expect("a temporary folder");
    std::fs::write(scratch.path().join("good.ts"), "export const wanted = 1;\n").expect("write");
    std::fs::write(scratch.path().join("bad.ts"), "export function wanted(((\n").expect("write");
    let code =
        Code::open(&Admission { workspace: scratch.path().to_path_buf(), sessions: SessionPolicy::Call }).expect("a folder");
    let Outcome::Incomplete { value, coverage } = find(&code, "wanted") else {
        panic!("a file that does not parse makes the answer incomplete");
    };
    assert_eq!(found(&value).len(), 1);
    assert_eq!(coverage.population(), 2);
    assert!(matches!(
        coverage.gaps(),
        [Gap::UnparsedFile { file, origin }]
            if file.as_str() == "bad.ts"
                && origin.source == code_contract::EvidenceSource::ExactSyntax
                && origin.program.name == "oxc"
    ));
    // Stopped before the first file, the question is cancelled.
    let request = Find::Name { expect: None, name: SymbolName::new(vec!["wanted".to_owned()]).expect("a name") };
    assert!(matches!(
        code.find(&request, || true),
        Outcome::Cancelled {}
    ));
}
