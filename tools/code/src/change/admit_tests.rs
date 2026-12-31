//! Admission of a plan: the shape that a plan must have before any file is read for a write.

use code_contract::{ChangePlan, ChangeRefusal, Edit, PlannedFile, Provider, Refusal, WorkspacePath};

use crate::change::edit_fixtures::edit as edit_in;

fn file(path: &str) -> WorkspacePath {
    WorkspacePath::parse(path).expect("a workspace path")
}

fn planned(path: &str, digest: &str) -> PlannedFile {
    PlannedFile { file: file(path), digest: digest.to_owned() }
}

fn edit(path: &str, new_text: &str) -> Edit {
    edit_in(path, (1, 1), (1, 2), new_text)
}

fn plan(files: Vec<PlannedFile>, edits: Vec<Edit>) -> ChangePlan {
    ChangePlan {
        rewrite_counts: Vec::new(),
        not_followed: Vec::new(),
        mentions: None,
        intent: None,
        edits,
        file_changes: Vec::new(),
        files,
        snapshot: "snapshot".to_owned(),
        provider: Provider { name: "tsrs".to_owned(), version: "1".to_owned() },
    }
}

/// The reason of the malformed-plan refusal that admission gives for a plan.
fn malformed_reason(plan: &ChangePlan) -> String {
    match super::admit(plan) {
        Err(Refusal::ChangeRefused { why: ChangeRefusal::MalformedPlan { reason } }) => reason,
        Err(other) => panic!("another refusal: {other:?}"),
        Ok(_) => panic!("the plan is admitted"),
    }
}

fn digest() -> String {
    blake3::hash(b"the bytes that were read")
        .to_hex()
        .to_string()
}

#[test]
fn a_plan_that_edits_no_file_is_malformed() {
    let reason = malformed_reason(&plan(Vec::new(), Vec::new()));
    assert_eq!(reason, "the plan edits no file");
}

#[test]
fn a_file_that_is_named_twice_is_malformed() {
    let digest = digest();
    let twice = plan(
        vec![planned("src/a.rs", &digest), planned("src/a.rs", &digest)],
        Vec::new(),
    );
    assert_eq!(malformed_reason(&twice), "the plan names src/a.rs twice");
}

#[test]
fn a_digest_that_is_not_a_blake3_digest_is_malformed() {
    let bad = plan(vec![planned("src/a.rs", "not-a-digest")], Vec::new());
    assert_eq!(
        malformed_reason(&bad),
        "the digest of src/a.rs is not a BLAKE3 digest"
    );
}

#[test]
fn an_edit_in_a_file_the_plan_does_not_list_is_malformed() {
    let unlisted = plan(
        vec![planned("src/a.rs", &digest())],
        vec![edit("src/b.rs", "x")],
    );
    assert_eq!(
        malformed_reason(&unlisted),
        "an edit names src/b.rs, which the plan does not list"
    );
}

#[test]
fn a_forged_move_that_only_lists_the_consumer_is_refused() {
    let source = file("src/old.ts");
    let consumer = planned("src/use.ts", &digest());
    let repair = edit("src/use.ts", "./new");
    let valid = plan(
        vec![planned("src/old.ts", &digest()), consumer.clone()],
        vec![repair.clone()],
    );
    let mut valid = valid;
    valid.intent = Some(code_contract::ChangeIntent::Move { from: source.clone(), to: file("src/new.ts"), accept_gaps: false });
    valid.file_changes = vec![code_contract::FileChange::Rename { from: source.clone(), to: file("src/new.ts") }];
    assert_eq!(
        super::admit(&valid)
            .expect("the source digest is present")
            .len(),
        2
    );
    let mut forged = plan(vec![consumer], vec![repair]);
    forged.intent = Some(code_contract::ChangeIntent::Move { from: source, to: file("src/new.ts"), accept_gaps: false });
    forged.file_changes = valid.file_changes;
    assert_eq!(
        super::admit(&forged).expect_err("a valid consumer digest cannot stand for the source"),
        Refusal::ChangeRefused {
            why: ChangeRefusal::MalformedPlan { reason: "the rename source src/old.ts has no listed prior digest".to_owned() },
        }
    );
}

#[test]
fn the_edits_of_each_file_stay_in_plan_order_under_that_file() {
    let digest = digest();
    let two_files = plan(
        vec![planned("src/a.rs", &digest), planned("src/b.rs", &digest)],
        vec![
            edit("src/a.rs", "first"),
            edit("src/b.rs", "second"),
            edit("src/a.rs", "third"),
        ],
    );
    let admitted = super::admit(&two_files).expect("the plan is admitted");
    let texts: Vec<(&str, Vec<&str>)> = admitted
        .iter()
        .map(|file| {
            let edits = file
                .edits
                .iter()
                .map(|edit| edit.new_text.as_str())
                .collect();
            (file.file.as_str(), edits)
        })
        .collect();
    assert_eq!(
        texts,
        [
            ("src/a.rs", vec!["first", "third"]),
            ("src/b.rs", vec!["second"]),
        ]
    );
}
