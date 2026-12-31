//! Population and language coverage through the real CLI.

use crate::keys::make_fixture;

use super::{incomplete_with_language_gap, one_examined_file, refused_for_no_provider, refused_for_no_supported_sources};

#[test]
fn unused_refuses_an_explicit_unsupported_target() {
    let root = make_fixture("admission-unread");
    refused_for_no_provider(root.path(), &["unused", "target.kt", "--json"], "target.kt");
}

#[test]
fn unused_names_an_unqualified_file_in_a_mixed_scope() {
    let root = make_fixture("admission-mixed");
    let answer = incomplete_with_language_gap(
        root.path(),
        &["unused", "src", "--json"],
        "src/unqualified.kt",
        "kt",
    );
    assert_eq!(answer["coverage"]["population"], 1, "{answer}");
}

#[test]
fn unused_counts_a_parsed_file_with_no_declarations() {
    let root = make_fixture("admission-no-declarations");
    std::fs::create_dir(root.path().join("node_modules")).expect("installed packages");
    let answer = one_examined_file(root.path(), &["unused", "src", "--json"]);
    assert_eq!(answer["value"]["unused"], serde_json::json!([]));
}

#[test]
fn unused_refuses_a_scope_with_only_an_unqualified_language() {
    let root = tempfile::tempdir().expect("a workspace");
    std::fs::write(root.path().join("only.kt"), "class Only\n").expect("an unsupported source");
    refused_for_no_supported_sources(root.path(), &["unused", "--json"]);
}

#[test]
fn refs_refuses_an_explicit_unsupported_target() {
    let root = make_fixture("admission-unread");
    refused_for_no_provider(
        root.path(),
        &["refs", "target.kt#needle", "--json"],
        "target.kt",
    );
}

#[test]
fn refs_names_unqualified_files_reached_by_a_symbol_query() {
    let root = make_fixture("admission-mixed");
    incomplete_with_language_gap(
        root.path(),
        &["refs", "src/target.ts#needle", "--json"],
        "src/unqualified.kt",
        "kt",
    );
}

#[test]
fn refs_counts_the_examined_declaration_file_without_references() {
    let root = make_fixture("admission-empty");
    one_examined_file(root.path(), &["refs", "src/empty.ts#lonely", "--json"]);
}

#[test]
fn reach_refuses_an_explicit_unsupported_target() {
    let root = make_fixture("admission-unread");
    refused_for_no_supported_sources(root.path(), &["reach", "--file", "target.kt", "--json"]);
}

#[test]
fn reach_names_unqualified_files_in_a_mixed_scope() {
    let root = make_fixture("admission-mixed");
    incomplete_with_language_gap(
        root.path(),
        &["reach", "--file", "src/target.ts", "--json"],
        "src/unqualified.kt",
        "kt",
    );
}

#[test]
fn reach_counts_a_parsed_empty_file() {
    let root = make_fixture("admission-no-declarations");
    std::fs::create_dir(root.path().join("node_modules")).expect("installed packages");
    one_examined_file(root.path(), &["reach", "--file", "src/empty.ts", "--json"]);
}

/// What a symbol refers to is read from its own text and resolved by its language's provider, so
/// a neighbor in a language that no provider reads, even one that spells the name, changes no
/// verdict of `uses`.
#[test]
fn uses_is_answered_beside_an_unqualified_neighbor() {
    let root = make_fixture("admission-mixed");
    let (status, answer) = super::answer(root.path(), &["uses", "src/target.ts#needle", "--json"]);
    assert_eq!(status, 0, "{answer}");
    assert_eq!(answer["kind"], "answered", "{answer}");
}

#[test]
fn a_shell_continuation_cannot_hide_an_unresolved_consumer_or_declaration() {
    let root = crate::keys::workspace(
        &[
            ("src/api.ts", "export const needle = 1;\n"),
            ("command.sh", "nee\\\ndle arg\n"),
            ("guide.md", "```bash\nnee\\\ndle() {\n```\n"),
        ],
        false,
    );
    incomplete_with_language_gap(
        root.path(),
        &["refs", "src/api.ts#needle", "--expect", "none", "--json"],
        "command.sh",
        "sh",
    );
    let (status, found) = super::answer(root.path(), &["find", "needle", "--json"]);
    assert_eq!(status, 2, "{found}");
    assert!(super::has_gap(&found, "guide.md"), "{found}");
}
