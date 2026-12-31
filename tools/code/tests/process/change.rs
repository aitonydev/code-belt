//! The acceptance of `change rename` and `change apply` on the Rust fixture: the plan against a key
//! counted by hand, an apply that the type check verifies, and a rename onto a taken name that is
//! refused with every file unchanged. The children hold the other cases and share the helpers of
//! `change/support.rs`. Every call gets its own receipts folder, so no test writes into the user's
//! state folder.

use serde_json::Value;

use crate::asking::{list, text};
use crate::keys::make_fixture;
use support::{
    apply_request, assert_applied_and_verified, assert_check_output, assert_failed_check, assert_incomplete, call,
    call_with_input, digests, edits, manifest, receipts, rename,
};

#[path = "change/actions.rs"]
mod actions;
#[path = "change/apply.rs"]
mod apply;
#[path = "change/batch.rs"]
mod batch;
#[path = "change/check_folder.rs"]
mod check_folder;
#[path = "change/components.rs"]
mod components;
#[path = "change/delete.rs"]
mod delete;
#[path = "change/edit_binding.rs"]
mod edit_binding;
#[path = "change/editor.rs"]
mod editor;
#[cfg(unix)]
#[path = "change/file_move.rs"]
mod file_move;
#[path = "change/module_move.rs"]
mod module_move;
#[path = "change/partial.rs"]
mod partial;
#[path = "change/project.rs"]
mod project;
#[path = "change/recover.rs"]
mod recover;
#[path = "change/replace.rs"]
mod replace;
#[path = "change/replace_refusals.rs"]
mod replace_refusals;
#[path = "change/rewrite.rs"]
mod rewrite;
#[path = "change/rewrite_file.rs"]
mod rewrite_file;
#[path = "change/rewrite_formats.rs"]
mod rewrite_formats;
#[path = "change/rewrite_python.rs"]
mod rewrite_python;
#[path = "change/rewrite_refusals.rs"]
mod rewrite_refusals;
#[path = "change/rewrite_settled.rs"]
mod rewrite_settled;
#[path = "change/rewrite_typescript.rs"]
mod rewrite_typescript;
#[path = "change/rust_member.rs"]
mod rust_member;
#[path = "change/shared_target.rs"]
mod shared_target;
#[path = "change/support.rs"]
mod support;
#[path = "change/typescript.rs"]
mod typescript;
#[path = "change/valibot_migration.rs"]
mod valibot_migration;

/// `helper` is called at 8:5 and declared at 12:4 of `src/lib.rs`, counted by hand.
const KEY: [&str; 2] = ["src/lib.rs:8:5-11=assist", "src/lib.rs:12:4-10=assist"];

#[test]
fn a_rename_is_planned_by_default_and_applied_and_verified_with_apply() {
    let root = make_fixture("rust");
    let state = tempfile::tempdir().expect("a state folder");
    let before = digests(root.path());
    let (code, planned) = rename(root.path(), state.path(), &["assist"]);
    assert_eq!(code, Some(0), "{planned}");
    assert_eq!(planned["value"]["effected"], "planned");
    assert_eq!(edits(&planned["value"]["plan"]["edits"]), KEY);
    assert_eq!(digests(root.path()), before, "a plan writes nothing");
    assert!(!receipts(state.path()).exists(), "a plan keeps no receipt");

    let (code, applied) = rename(root.path(), state.path(), &["assist", "--apply"]);
    assert_eq!(code, Some(0), "{applied}");
    assert_eq!(applied["value"]["effected"], "applied");
    assert_eq!(edits(&applied["value"]["done"]["edits"]), KEY);
    assert_eq!(
        applied["value"]["done"]["verification"],
        serde_json::json!({ "kind": "passed", "by": "cargo check --offline --quiet --all-targets --message-format=json" })
    );
    let lib = std::fs::read_to_string(root.path().join("src/lib.rs")).expect("the edited file");
    assert!(lib.contains("    assist(side) + shapes") && lib.contains("fn assist(side: u32)"));
    assert!(!lib.contains("helper"));
    let id = text(&applied["value"]["done"]["recovery"]["receipt"]);
    assert!(
        receipts(state.path())
            .join(id)
            .join("manifest.json")
            .is_file()
    );
}

#[test]
fn a_rename_onto_a_taken_name_is_refused_and_every_file_keeps_its_hash() {
    let root = make_fixture("rust");
    let state = tempfile::tempdir().expect("a state folder");
    let before = digests(root.path());
    let (code, answer) = rename(root.path(), state.path(), &["never_used", "--apply"]);
    assert_eq!(code, Some(3), "{answer}");
    assert_eq!(answer["refusal"]["why"]["kind"], "name_taken");
    // `never_used` is spelled in code at 22:4 of `src/lib.rs`; the comment and the string that
    // spell it are no code.
    let at: Vec<String> = list(&answer["refusal"]["why"]["at"])
        .iter()
        .map(|span| {
            format!(
                "{}:{}:{}",
                text(&span["file"]),
                span["start"]["line"],
                span["start"]["column"]
            )
        })
        .collect();
    assert_eq!(at, ["src/lib.rs:22:4"]);
    assert_eq!(digests(root.path()), before);
    assert!(
        !receipts(state.path()).exists(),
        "a refused change keeps no receipt"
    );
    let (code, answer) = rename(root.path(), state.path(), &["not a name"]);
    assert_eq!(
        (code, &answer["refusal"]["why"]["kind"]),
        (Some(3), &Value::from("not_a_name"))
    );
}

#[test]
fn a_ruby_rename_is_refused_before_any_file_changes() {
    let root = tempfile::tempdir().expect("a project");
    let source = root.path().join("pixel_limit.rb");
    let text = "class PixelLimit\n  LIMIT = 3\nend\n";
    std::fs::write(&source, text).expect("a Ruby file");
    let state = tempfile::tempdir().expect("a state folder");
    let arguments = [
        "change",
        "rename",
        "pixel_limit.rb#PixelLimit",
        "SizeLimit",
        "--apply",
        "--json",
    ];
    let output = call(root.path(), state.path(), &arguments, None, &[]);
    let answer: Value = serde_json::from_slice(&output.stdout).expect("one line of JSON");
    assert_eq!(
        (output.status.code(), &answer["refusal"]["why"]["kind"]),
        (Some(3), &Value::from("unsupported_writer")),
        "{answer}"
    );
    assert_eq!(
        std::fs::read_to_string(&source).expect("the Ruby file"),
        text
    );
    assert!(
        !receipts(state.path()).exists(),
        "a refused change keeps no receipt"
    );
}
