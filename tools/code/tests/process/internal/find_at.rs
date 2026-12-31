//! The place form of `find` on the fixtures and on small cases: the TypeScript cases of the key,
//! the Rust alias, each refusal, a definition the workspace does not hold and one Code Belt cannot
//! read. Each test copies its files into a folder of its own and asks the pinned language servers.

use std::num::NonZeroU32;
use std::path::Path;

use ait_core::Outcome;
use code_contract::{Definition, Find, FindAnswer, FindOutcome, Position, WorkspacePath};
use serde_json::Value;

use super::fixture;
use crate::matching_process::workspace as tree;
use crate::{Admission, Code, SessionPolicy};

#[path = "find_at_refusals.rs"]
mod refusals;

#[path = "find_at_definitions.rs"]
mod definitions;

const TSCONFIG: &str = r#"{ "compilerOptions": { "strict": true, "target": "es2022", "module": "esnext", "moduleResolution": "bundler", "noEmit": true } }"#;

fn open(root: &Path) -> Code {
    Code::open(&Admission { workspace: root.to_path_buf(), sessions: SessionPolicy::Call }).expect("the workspace is a folder")
}

fn place(code: &Code, file: &str, line: u32, column: u32) -> FindOutcome {
    let at = Position {
        line: NonZeroU32::new(line).expect("a line counted from 1"),
        column: NonZeroU32::new(column).expect("a column counted from 1"),
    };
    let file = WorkspacePath::parse(file).expect("a path of the workspace");
    code.find(&Find::Place { file, at, expect: None }, || false)
}

/// The one definition of an answered place.
fn only_definition(value: &FindAnswer) -> &Definition {
    let FindAnswer::Place { definitions } = value else {
        panic!("a place request answers places")
    };
    let [definition] = definitions.as_slice() else {
        panic!("one definition, found {}", definitions.len())
    };
    definition
}

/// The first place, outside an import, where the name is a whole word: the place that asks for it.
fn first_use(root: &Path, file: &str, name: &str) -> (u32, u32) {
    let text = std::fs::read_to_string(root.join(file)).expect("the asking file");
    let is_word = |c: char| c.is_alphanumeric() || c == '_' || c == '$';
    let found = text
        .lines()
        .enumerate()
        .filter(|(_, line)| !line.trim_start().starts_with("import"))
        .find_map(|(index, line)| {
            line.match_indices(name).find_map(|(start, _)| {
                let before = line[..start].chars().next_back();
                let after = line[start + name.len()..].chars().next();
                (!before.is_some_and(is_word) && !after.is_some_and(is_word)).then_some((index, start))
            })
        });
    let (index, start) = found.unwrap_or_else(|| panic!("{file} holds no use of {name} outside an import"));
    (
        u32::try_from(index + 1).expect("a line"),
        u32::try_from(start + 1).expect("a column"),
    )
}

/// A copy of a fixture folder, without its key and its spec.
fn copy_of(name: &str) -> tempfile::TempDir {
    let root = tempfile::tempdir().expect("a temporary folder");
    let source = fixture().parent().expect("the fixtures").join(name);
    copy_tree(&source, root.path());
    root
}

fn copy_tree(source: &Path, target: &Path) {
    for entry in std::fs::read_dir(source).expect("the fixture") {
        let entry = entry.expect("an entry of the fixture");
        let name = entry.file_name();
        if name
            .to_str()
            .is_some_and(|n| n == "key.json" || n == "spec.json")
        {
            continue;
        }
        let destination = target.join(&name);
        if entry.file_type().expect("a type").is_dir() {
            std::fs::create_dir_all(&destination).expect("a folder");
            copy_tree(&entry.path(), &destination);
        } else {
            std::fs::copy(entry.path(), destination).expect("a file");
        }
    }
}

/// The TypeScript fixture with the link that a workspace install makes for `@fix/core`.
/// Without the link, the import does not resolve, and the server answers with the import itself.
fn linked_fixture() -> tempfile::TempDir {
    let root = super::fixture_workspace();
    std::fs::create_dir_all(root.path().join("node_modules/@fix")).expect("node_modules");
    std::os::unix::fs::symlink(
        "../../packages/core",
        root.path().join("node_modules/@fix/core"),
    )
    .expect("the workspace link");
    root
}

/// Each case of `definitions` in the key: the place of the asked name gives exactly the declaration
/// that the key expects. The cases of the key are the denominator of the count.
#[test]
fn a_place_gives_the_declaration_that_the_key_expects_for_each_case() {
    let key: Value =
        serde_json::from_str(&std::fs::read_to_string(fixture().join("key.json")).expect("the key")).expect("JSON");
    let cases = key["definitions"]["cases"]
        .as_array()
        .expect("the cases of definitions");
    let workspace = linked_fixture();
    let code = open(workspace.path());
    let mut passed = 0;
    for case in cases {
        let ask = case["ask"].as_str().expect("ask");
        let expect = case["expect"].as_str().expect("expect");
        let (file, name) = ask.split_once('#').expect("file#name");
        let (line, column) = first_use(workspace.path(), file, name);
        let Outcome::Answered { value, .. } = place(&code, file, line, column) else {
            panic!("{ask}: not answered");
        };
        let Definition::Workspace { found, .. } = only_definition(&value) else {
            panic!("{ask}: the declaration is outside the workspace");
        };
        let (want_file, want_name) = expect.split_once('#').expect("file#name");
        assert_eq!(
            (
                found.declaration.span.file().as_str(),
                found.name.to_string()
            ),
            (want_file, want_name.to_owned()),
            "{ask}"
        );
        passed += 1;
    }
    assert_eq!(cases.len(), 6, "the key holds six definition cases");
    assert_eq!(passed, cases.len(), "every case passes");
}

/// A call through an import alias: `salute` is `welcome` imported as `salute`, and the place
/// gives the declaration in the file that defines it.
#[test]
fn a_rust_place_through_an_import_alias_names_the_declaration_in_another_file() {
    let workspace = copy_of("rust-constructs");
    let code = open(workspace.path());
    let Outcome::Answered { value, .. } = place(&code, "src/lib.rs", 15, 17) else {
        panic!("the call through the alias is not answered");
    };
    let Definition::Workspace { found, .. } = only_definition(&value) else {
        panic!("the declaration is outside the workspace");
    };
    assert_eq!(found.declaration.span.file().as_str(), "src/greet.rs");
    assert_eq!(found.declaration.span.start().line.get(), 2);
    assert_eq!(found.declaration.span.start().column.get(), 8);
    assert_eq!(found.name.to_string(), "welcome");
}
