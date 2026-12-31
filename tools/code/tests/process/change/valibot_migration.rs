//! A library migration through one settled `change rewrite`: a small TypeScript project of five
//! files that import Valibot is rewritten to Effect Schema by 30 rules in one request. It is the
//! shape of the real migration of ait-docs (24 files, about 2,300 references, 6 December 2026): nested
//! calls, a namespace import, type positions, and a file that has a `v` of its own and no Valibot.
//! The rules do the mechanical forms, `pipe` with its simple checks included; the forms that need a
//! person (`regex`, `transform` and `check` inside a pipe, a helper that the project must define)
//! stay as they were and make the check fail with a count.

use std::path::Path;

use serde_json::Value;

use super::call_with_input;
use crate::asking::text;

fn fixture() -> std::path::PathBuf {
    crate::asking::workspace_root().join("tools/code/tests/fixtures/valibot-migration")
}

/// Every file under `folder`, as its path from `folder` and its text.
fn files_under(folder: &Path) -> Vec<(String, String)> {
    let mut found = Vec::new();
    collect(folder, folder, &mut found);
    found.sort();
    found
}

fn collect(base: &Path, folder: &Path, found: &mut Vec<(String, String)>) {
    let entries = std::fs::read_dir(folder).expect("a folder of the fixture");
    for path in entries.map(|entry| entry.expect("an entry").path()) {
        if path.is_dir() {
            collect(base, &path, found);
        } else {
            let name = path.strip_prefix(base).expect("inside the folder");
            let content = std::fs::read_to_string(&path).expect("a text file");
            found.push((name.display().to_string(), content));
        }
    }
}

#[test]
fn one_settled_request_migrates_the_mechanical_forms_and_leaves_the_look_alike_and_the_tail() {
    let before = files_under(&fixture().join("before"));
    let pairs: Vec<(&str, &str)> = before
        .iter()
        .map(|(name, content)| (name.as_str(), content.as_str()))
        .collect();
    let root = crate::keys::workspace(&pairs, false);
    let state = tempfile::tempdir().expect("a state folder");
    let request = std::fs::read(fixture().join("request.json")).expect("the request");
    let arguments = ["change", "rewrite", "--request", "-", "--json"];
    let output = call_with_input(root.path(), state.path(), &arguments, Some(&request), &[]);
    let answer: Value = serde_json::from_slice(&output.stdout).expect("one line of JSON");
    assert_eq!(output.status.code(), Some(2), "{answer}");
    assert_eq!(answer["value"]["effected"], "applied", "{answer}");
    for (name, expected) in files_under(&fixture().join("after")) {
        let written = std::fs::read_to_string(root.path().join(&name)).expect("a file");
        assert_eq!(written, expected, "{name}");
    }
    let verification = &answer["value"]["done"]["verification"];
    assert_eq!(
        verification["kind"], "failed",
        "the tail is still to do: {answer}"
    );
    let summary = text(&verification["output"]);
    assert!(
        summary
            .lines()
            .any(|line| line.contains(" errors in ") && line.contains("TS2304")),
        "the failed check opens with its count: {summary}"
    );
}
