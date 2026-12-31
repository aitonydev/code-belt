//! The Go and Python checks of an applied change, run on a project they compile: an error that the
//! change adds ends the verification, and one that was there before does not.

use std::collections::{BTreeMap, BTreeSet};

use super::{Check, Unverified};
use crate::Ending;
use crate::provider::Language;

/// The verdict of the check of `language` over a change of `file` from `before` to `after`.
fn verdict(language: Language, project: &[(&str, &str)], file: &str, after: &str) -> Result<Option<String>, Ending> {
    let root = tempfile::tempdir().expect("a project folder");
    for (name, text) in project {
        std::fs::write(root.path().join(name), text).expect("a project file");
    }
    let stop = || false;
    let check = Check::read(
        root.path(),
        language,
        &BTreeMap::new(),
        &BTreeMap::new(),
        &BTreeSet::new(),
        &stop,
    )
    .unwrap_or_else(|_| panic!("the check of the language must be read"))
    .measured(root.path(), None);
    std::fs::write(root.path().join(file), after).expect("the changed file");
    check.verify(root.path()).map_err(ending)
}

/// The ending of a check that did not verify, whether or not it ran to its end.
fn ending(unverified: Unverified) -> Ending {
    match unverified {
        Unverified::Unfinished(ending) | Unverified::FailedBefore(ending) | Unverified::Failed(ending) => ending,
    }
}

/// The refusal that ends a verification, as its JSON.
fn refused_output(verdict: Result<Option<String>, Ending>) -> String {
    match verdict {
        Err(Ending::Refused(refusal)) => serde_json::to_string(&refusal).expect("a refusal as JSON"),
        Err(Ending::Unavailable(_) | Ending::Cancelled) => {
            panic!("the added error must refuse the change, not end it otherwise")
        }
        Ok(passed) => panic!("the added error must end the verification, got {passed:?}"),
    }
}

/// The note of a verification that passed, or a panic that names how it ended.
fn passed(verdict: Result<Option<String>, Ending>) -> Option<String> {
    match verdict {
        Ok(note) => note,
        Err(ending) => panic!("the check must pass, got {}", refused_output(Err(ending))),
    }
}

const GO_MOD: (&str, &str) = ("go.mod", "module example.com/m\n\ngo 1.22\n");
const GO_SOURCE: &str = "package m\n\nfunc Add(a, b int) int { return a + b }\n\nfunc Twice(a int) int { return Add(a, a) }\n";

#[test]
#[ignore = "requires the Go toolchain on PATH, which the repository does not pin"]
fn a_go_change_that_leaves_a_name_undefined_fails_its_check() {
    let renamed_alone = GO_SOURCE.replacen("func Add", "func Plus", 1);
    let output = refused_output(verdict(
        Language::Go,
        &[GO_MOD, ("m.go", GO_SOURCE)],
        "m.go",
        &renamed_alone,
    ));
    assert!(output.contains("undefined: Add"), "{output}");
}

#[test]
#[ignore = "requires the Go toolchain on PATH, which the repository does not pin"]
fn a_go_error_there_before_the_change_is_not_the_changes() {
    let broken = format!("{GO_SOURCE}\nfunc Lost() int {{ return missing }}\n");
    let changed = broken.replace("a + b", "b + a");
    let note = passed(verdict(
        Language::Go,
        &[GO_MOD, ("m.go", &broken)],
        "m.go",
        &changed,
    ));
    assert!(note.is_some_and(|note| note.contains("failed before the change")));
}

const PYTHON_SOURCE: &str =
    "def add(a: int, b: int) -> int:\n    return a + b\n\n\ndef twice(a: int) -> int:\n    return add(a, a)\n";

#[test]
#[ignore = "requires the private pinned basedpyright 1.40.3 program"]
fn a_python_change_that_leaves_a_name_undefined_fails_its_check() {
    let renamed_alone = PYTHON_SOURCE.replacen("def add", "def plus", 1);
    let output = refused_output(verdict(
        Language::Python,
        &[("m.py", PYTHON_SOURCE)],
        "m.py",
        &renamed_alone,
    ));
    assert!(output.contains("reportUndefinedVariable"), "{output}");
}

#[test]
#[ignore = "requires the private pinned basedpyright 1.40.3 program"]
fn a_python_change_that_keeps_every_name_passes_its_check() {
    let renamed = PYTHON_SOURCE.replace("add", "plus");
    let note = passed(verdict(
        Language::Python,
        &[("m.py", PYTHON_SOURCE)],
        "m.py",
        &renamed,
    ));
    assert_eq!(note, None);
}

#[test]
fn a_java_project_without_a_maven_or_gradle_build_has_no_check() {
    let root = tempfile::tempdir().expect("a project folder");
    let stop = || false;
    let read = Check::read(
        root.path(),
        Language::Java,
        &BTreeMap::new(),
        &BTreeMap::new(),
        &BTreeSet::new(),
        &stop,
    );
    let output = match read {
        Err(Ending::Refused(refusal)) => serde_json::to_string(&refusal).expect("a refusal as JSON"),
        Err(Ending::Unavailable(_) | Ending::Cancelled) | Ok(_) => panic!("a Java project with no build must be refused"),
    };
    assert!(output.contains("Maven or Gradle"), "{output}");
}

/// A JavaScript project with no config is checked by a list of its files, and a move puts the new
/// path in that list. The errors that it had before must still be counted before the file is there.
#[test]
fn a_moved_file_of_a_project_that_already_has_errors_adds_none() {
    let root = tempfile::tempdir().expect("a project folder");
    let at = |name: &str| root.path().join(name);
    let moved = "exports.limit = (given) => given;\n";
    std::fs::write(at("limiter.js"), moved).expect("the file that moves");
    std::fs::write(
        at("main.js"),
        "const { limit } = require('./limiter');\nlimit(lost);\n",
    )
    .expect("its reader");
    let path = |name: &str| code_contract::WorkspacePath::parse(name).expect("a workspace path");
    let stop = || false;
    let check = Check::read(
        root.path(),
        Language::TypeScript,
        &BTreeMap::new(),
        &BTreeMap::from([(path("rate-limiter.js"), path("limiter.js"))]),
        &BTreeSet::from([path("limiter.js")]),
        &stop,
    )
    .unwrap_or_else(|_| panic!("the check of the language must be read"))
    .measured(root.path(), None);
    std::fs::rename(at("limiter.js"), at("rate-limiter.js")).expect("the move");
    std::fs::write(
        at("main.js"),
        "const { limit } = require('./rate-limiter');\nlimit(lost);\n",
    )
    .expect("the reader's new path");
    let note = passed(check.verify(root.path()).map_err(ending));
    assert!(note.is_some_and(|note| note.contains("failed before the change")));
}

#[test]
fn each_ruby_file_of_a_change_is_given_to_the_syntax_check_and_no_other_file_is() {
    let texts = ["lib/a.rb", "README.md", "tasks/b.rake"].map(|file| {
        let file = code_contract::WorkspacePath::parse(file).expect("a path");
        (file, (String::new(), blake3::hash(b"")))
    });
    assert_eq!(
        super::ruby_checks(&texts.into()),
        [
            ["ruby", "-c", "./lib/a.rb"],
            ["ruby", "-c", "./tasks/b.rake"]
        ]
    );
}
