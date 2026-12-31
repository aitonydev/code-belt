//! The refusals and the gaps of `change rewrite`. Each refusal names its reason, exits with the refusal
//! code and leaves every byte of the fixture and every receipt as they were. A gap of the search keeps
//! the outcome incomplete, and the matches that were found are still planned.

use std::path::Path;

use serde_json::Value;

use super::digests;
use super::receipts;
use super::rewrite::{rewrite, rewrite_in};
use crate::asking::{list, text};
use crate::keys::{make_fixture, workspace};

#[test]
fn a_ruby_call_rewrite_leaves_an_unmentioned_block_unchanged() {
    let sources = [
        (
            "badge.rb",
            "tag.span(\"outer\") do\n  \"nested behavior\"\nend\n",
        ),
        (
            "label.rb",
            "tag.span(\"label\") { \"explicit behavior\" }\n",
        ),
    ];
    let root = workspace(&sources, true);
    let state = tempfile::tempdir().expect("a state folder");
    let (code, answer) = rewrite_in(
        "ruby",
        root.path(),
        state.path(),
        "tag.span($$$A)",
        "tag.public_send(:span, $$$A)",
        &["--apply"],
    );
    assert_eq!(code, Some(2), "{answer}");
    assert_eq!(answer["kind"], "incomplete", "{answer}");
    assert_eq!(answer["value"]["effected"], "planned", "{answer}");
    assert!(
        list(&answer["value"]["plan"]["edits"]).is_empty(),
        "{answer}"
    );
    let gaps = list(&answer["coverage"]["gaps"]);
    assert_eq!(gaps.len(), 2, "{answer}");
    for (gap, file) in gaps.iter().zip(["badge.rb", "label.rb"]) {
        assert_eq!(gap["gap"]["file"], file, "{answer}");
        assert!(
            text(&gap["gap"]["reason"]).contains("include the block in the pattern"),
            "{answer}"
        );
    }
    for (file, original) in sources {
        assert_eq!(
            std::fs::read_to_string(root.path().join(file)).expect("a Ruby source"),
            original
        );
    }
    assert!(!receipts(state.path()).exists());
}

#[test]
fn a_ruby_call_rewrite_can_include_the_block_it_matches() {
    let root = workspace(
        &[(
            "badge.rb",
            "tag.span(\"outer\") do\n  \"nested behavior\"\nend\n",
        )],
        true,
    );
    let state = tempfile::tempdir().expect("a state folder");
    let (code, answer) = rewrite_in(
        "ruby",
        root.path(),
        state.path(),
        "tag.span($$$A) do\n  $$$BODY\nend",
        "tag.public_send(:span, $$$A) do\n  $$$BODY\nend",
        &[],
    );
    assert_eq!(code, Some(0), "{answer}");
    assert_eq!(answer["kind"], "answered", "{answer}");
    let edits = list(&answer["value"]["plan"]["edits"]);
    assert_eq!(edits.len(), 1, "{answer}");
    assert_eq!(
        edits[0]["newText"],
        "tag.public_send(:span, \"outer\") do\n  \"nested behavior\"\nend"
    );
}

/// Appends a text to `src/lib.rs` of the fixture, so that a test has a case to refuse.
fn append_to_lib(root: &Path, text: &str) {
    let lib = root.join("src/lib.rs");
    let mut source = std::fs::read_to_string(&lib).expect("the source");
    source.push_str(text);
    std::fs::write(&lib, source).expect("the appended text");
}

/// Asks for an applied rewrite that must be refused: exit 3, no byte changed, and no receipt kept.
fn refused_apply(root: &Path, state: &Path, pattern: &str, replacement: &str, more: &[&str]) -> Value {
    let before = digests(root);
    let mut arguments = vec!["--apply"];
    arguments.extend(more);
    let (code, answer) = rewrite(root, state, pattern, replacement, &arguments);
    assert_eq!(code, Some(3), "{answer}");
    assert_eq!(answer["kind"], "refused", "{answer}");
    assert_eq!(digests(root), before, "a refused rewrite writes nothing");
    assert!(
        !receipts(state).exists(),
        "a refused rewrite keeps no receipt"
    );
    answer
}

#[test]
fn a_template_that_names_an_uncaptured_name_is_refused_by_name() {
    let root = make_fixture("rust");
    let state = tempfile::tempdir().expect("a state folder");
    let answer = refused_apply(
        root.path(),
        state.path(),
        "helper($ARG)",
        "helper($NOPE)",
        &[],
    );
    assert_eq!(
        answer["refusal"]["why"]["kind"], "rewrite_unknown_capture",
        "{answer}"
    );
    assert_eq!(answer["refusal"]["why"]["capture"], "NOPE", "{answer}");
}

#[test]
fn two_overlapping_matches_are_refused_with_both_places() {
    let root = make_fixture("rust");
    let state = tempfile::tempdir().expect("a state folder");
    append_to_lib(
        root.path(),
        "\nfn nested(x: u32) -> u32 {\n    helper(helper(x))\n}\n",
    );
    let answer = refused_apply(
        root.path(),
        state.path(),
        "helper($ARG)",
        "helper($ARG + 0)",
        &[],
    );
    let why = &answer["refusal"]["why"];
    assert_eq!(why["kind"], "rewrite_overlap", "{answer}");
    assert_eq!(why["first"]["start"]["line"], 35, "{answer}");
    assert_eq!(why["first"]["start"]["column"], 5, "{answer}");
    assert_eq!(why["second"]["start"]["line"], 35, "{answer}");
    assert_eq!(why["second"]["start"]["column"], 12, "{answer}");
}

#[test]
fn a_rewrite_that_leaves_a_file_unparsed_is_refused_by_name() {
    let root = make_fixture("rust");
    let state = tempfile::tempdir().expect("a state folder");
    let answer = refused_apply(
        root.path(),
        state.path(),
        "helper($ARG)",
        "helper($ARG",
        &[],
    );
    assert_eq!(
        answer["refusal"]["why"]["kind"], "rewritten_not_parsed",
        "{answer}"
    );
    assert_eq!(answer["refusal"]["why"]["file"], "src/lib.rs", "{answer}");
}

#[test]
fn a_pattern_that_is_empty_or_does_not_parse_is_refused_before_any_file_is_read() {
    let root = make_fixture("rust");
    let state = tempfile::tempdir().expect("a state folder");
    for pattern in ["  ", "helper("] {
        let answer = refused_apply(root.path(), state.path(), pattern, "x", &[]);
        assert_eq!(
            answer["refusal"]["why"]["kind"], "pattern_not_admitted",
            "{answer}"
        );
    }
}

#[test]
fn a_scope_that_does_not_exist_is_refused_and_not_answered_as_empty() {
    let root = make_fixture("rust");
    let state = tempfile::tempdir().expect("a state folder");
    let answer = refused_apply(
        root.path(),
        state.path(),
        "helper($ARG)",
        "helper($ARG + 0)",
        &["--scope", "src/missing.rs"],
    );
    assert_eq!(
        answer["refusal"]["kind"], "target_file_not_read",
        "{answer}"
    );
    assert_eq!(answer["refusal"]["file"], "src/missing.rs", "{answer}");
}

#[test]
fn a_pattern_with_no_match_is_answered_with_no_edit_and_writes_nothing() {
    let root = make_fixture("rust");
    let state = tempfile::tempdir().expect("a state folder");
    let before = digests(root.path());
    let (code, answer) = rewrite(
        root.path(),
        state.path(),
        "never_called($ARG)",
        "x($ARG)",
        &["--apply"],
    );
    assert_eq!(code, Some(0), "{answer}");
    assert_eq!(answer["kind"], "answered", "{answer}");
    assert_eq!(answer["value"]["effected"], "planned", "{answer}");
    assert_eq!(list(&answer["value"]["plan"]["edits"]).len(), 0, "{answer}");
    assert_eq!(
        answer["coverage"]["population"], 2,
        "two Rust files were searched"
    );
    assert_eq!(digests(root.path()), before, "nothing was written");
    assert!(!receipts(state.path()).exists(), "no receipt was kept");
}

#[test]
fn an_unparsed_file_leaves_the_rewrite_incomplete_only_when_it_spells_the_words_of_the_pattern() {
    let root = make_fixture("rust");
    let state = tempfile::tempdir().expect("a state folder");
    std::fs::write(
        root.path().join("src/broken.rs"),
        "fn broken( { helper(1)\n",
    )
    .expect("the broken file");
    std::fs::write(root.path().join("src/other.rs"), "fn other( {\n").expect("a broken file without the name");
    let (code, answer) = rewrite(
        root.path(),
        state.path(),
        "helper($ARG)",
        "helper($ARG + 0)",
        &[],
    );
    assert_eq!(code, Some(2), "{answer}");
    assert_eq!(answer["kind"], "incomplete", "{answer}");
    assert_eq!(
        answer["coverage"]["population"], 4,
        "four Rust files were examined"
    );
    let gaps = list(&answer["coverage"]["gaps"]);
    assert_eq!(gaps.len(), 1, "{answer}");
    assert_eq!(gaps[0]["kind"], "search", "{answer}");
    assert_eq!(gaps[0]["gap"]["kind"], "unparsed_file", "{answer}");
    assert_eq!(text(&gaps[0]["gap"]["file"]), "src/broken.rs");
    let planned = list(&answer["value"]["plan"]["edits"]);
    assert_eq!(
        planned.len(),
        1,
        "the matches that were found are still planned: {answer}"
    );
}

#[test]
fn an_applied_rewrite_writes_nothing_when_a_candidate_could_not_be_read() {
    let root = make_fixture("rust");
    let state = tempfile::tempdir().expect("a state folder");
    std::fs::write(
        root.path().join("src/broken.rs"),
        "fn broken( { helper(1)\n",
    )
    .expect("the broken candidate");
    let before = digests(root.path());
    let (code, answer) = rewrite(
        root.path(),
        state.path(),
        "helper($ARG)",
        "helper($ARG + 0)",
        &["--apply"],
    );
    assert_eq!(
        (code, &answer["kind"], &answer["value"]["effected"]),
        (Some(2), &Value::from("incomplete"), &Value::from("planned")),
        "{answer}"
    );
    assert_eq!(list(&answer["value"]["plan"]["edits"]).len(), 1, "{answer}");
    assert_eq!(
        answer["coverage"]["gaps"][0]["gap"]["file"], "src/broken.rs",
        "{answer}"
    );
    assert_eq!(
        digests(root.path()),
        before,
        "a rewrite with unresolved matches writes nothing"
    );
    assert!(!receipts(state.path()).exists(), "no receipt was kept");
}
