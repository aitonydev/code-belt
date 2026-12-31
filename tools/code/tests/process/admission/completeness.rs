//! Unavailable or unexamined work never becomes a complete empty result.

use crate::keys::{make_fixture, workspace};

use super::answer;

fn unsupported_uses(fixture: &str, file: &str) {
    let root = make_fixture(fixture);
    let target = format!("{file}#needle");
    super::refused_for_no_provider(root.path(), &["uses", &target, "--json"], file);
}

/// A Python symbol is read by its grammar and asked of basedpyright: with the server missing, the
/// question is unavailable and names it, and it is never refused as a file no provider reads.
#[test]
fn uses_asks_the_language_server_of_a_python_symbol() {
    let root = make_fixture("admission-python");
    let output = crate::asking::code(root.path(), &["uses", "target.py#needle", "--json"]);
    let reply: serde_json::Value = serde_json::from_slice(&output.stdout).expect("a JSON answer");
    assert_ne!(reply["kind"], "refused", "{reply}");
    if reply["kind"] == "unavailable" {
        assert!(
            reply["missing"]["what"]
                .as_str()
                .is_some_and(|what| what.contains("basedpyright")),
            "{reply}"
        );
    }
}

#[test]
fn uses_refuses_the_unsupported_target_even_with_a_supported_neighbor() {
    unsupported_uses("admission-mixed", "src/unqualified.kt");
}

#[test]
fn an_empty_workspace_is_not_an_answered_name_search() {
    let root = tempfile::tempdir().expect("an empty workspace");
    super::refused_for_no_supported_sources(root.path(), &["find", "missing", "--json"]);
}

#[test]
fn a_workspace_with_only_an_unqualified_language_is_refused() {
    let root = workspace(&[("Only.kt", "class Only\n")], false);
    super::refused_for_no_supported_sources(root.path(), &["find", "missing", "--json"]);
}

#[cfg(unix)]
#[test]
fn an_unreadable_syntax_file_is_a_gap_rather_than_an_examined_file() {
    use std::os::unix::fs::PermissionsExt;

    let file = "src/blocked.py";
    let root = workspace(
        &[
            ("src/kept.ts", "export const needle = 1;\n"),
            (file, "def needle():\n    return 2\n"),
        ],
        false,
    );
    let blocked = root.path().join(file);
    std::fs::set_permissions(&blocked, std::fs::Permissions::from_mode(0o0)).expect("an unreadable fixture source");
    assert!(
        std::fs::read_to_string(&blocked).is_err(),
        "the fixture must be unreadable"
    );
    let (status, result) = answer(root.path(), &["find", "needle", "--json"]);
    assert_eq!(status, 2, "{result}");
    assert_eq!(result["kind"], "incomplete", "{result}");
    assert_eq!(result["coverage"]["population"], 1, "{result}");
    assert_eq!(
        result["value"]["found"].as_array().expect("matches").len(),
        1
    );
    let gaps = result["coverage"]["gaps"].as_array().expect("named gaps");
    assert_eq!(gaps.len(), 1, "{result}");
    assert_eq!(gaps[0]["kind"], "unreadable_file", "{result}");
    assert_eq!(gaps[0]["file"], file, "{result}");
}
