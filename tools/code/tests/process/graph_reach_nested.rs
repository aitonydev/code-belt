//! Reach over a test target whose path climbs out of its package, and over the files that no
//! target compiles: the target is walked, and each other file is left out with its reason.

use serde_json::json;

use crate::asking::code;
use crate::graph::answer;
use crate::keys::make_fixture;

#[test]
fn a_test_target_whose_path_climbs_out_of_its_package_is_walked() {
    let root = make_fixture("rust-nested-target");
    let found = answer(
        root.path(),
        &["reach", "--file", "tests/acceptance/helper.rs", "--json"],
        0,
    );
    assert_eq!(found["kind"], "answered");
    assert_eq!(
        found["value"]["tests"],
        json!(["tests/acceptance/helper.rs", "tests/acceptance/main.rs"])
    );
}

#[test]
fn files_that_no_target_compiles_are_left_out_with_their_reason() {
    let root = make_fixture("rust-nested-target");
    let found = answer(
        root.path(),
        &["reach", "--file", "crates/app/src/lib.rs", "--json"],
        0,
    );
    assert_eq!(found["kind"], "answered");
    assert_eq!(
        found["value"]["leftOut"],
        json!([
            {"file": "scripts/tool.py", "reason": "other_language"},
            {"file": "tests/stray/data.rs", "reason": "not_compiled"},
        ])
    );
}

#[test]
fn the_text_verdict_names_each_left_out_file_and_its_reason() {
    let root = make_fixture("rust-nested-target");
    let output = code(root.path(), &["reach", "--file", "crates/app/src/lib.rs"]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let text = String::from_utf8(output.stdout).expect("a text verdict");
    assert!(text.contains("left out:"), "{text}");
    assert!(
        text.contains("not compiled by any Cargo target, and unchanged"),
        "{text}"
    );
    assert!(text.contains("    tests/stray/data.rs"), "{text}");
    assert!(text.contains("another language than the change"), "{text}");
    assert!(text.contains("    scripts/tool.py"), "{text}");
}

#[test]
fn a_change_in_a_language_whose_imports_no_reader_reads_keeps_every_such_file_open() {
    let root = crate::keys::workspace(
        &[
            ("lib/base.sh", "helper() { :; }\n"),
            ("lib/user.sh", ". lib/base.sh\nhelper\n"),
            ("src/app.ts", "export const app = 1;\n"),
        ],
        false,
    );
    let found = answer(
        root.path(),
        &["reach", "--file", "lib/base.sh", "--json"],
        2,
    );
    let gaps = crate::asking::list(&found["coverage"]["gaps"]);
    assert!(
        gaps.iter()
            .any(|gap| gap["file"] == "lib/user.sh" && gap["kind"] == "unread_language"),
        "{found}"
    );
}

#[test]
#[ignore = "requires the private pinned basedpyright 1.40.3 program"]
fn direct_reach_of_a_python_symbol_answers_from_its_compiler_without_a_module_graph() {
    let root = crate::keys::workspace(
        &[
            ("pkg/__init__.py", ""),
            ("pkg/base.py", "def helper():\n    pass\n"),
            ("pkg/user.py", "from pkg.base import helper\nhelper()\n"),
        ],
        false,
    );
    let found = answer(
        root.path(),
        &[
            "reach",
            "--symbol",
            "pkg/base.py#helper",
            "--depth",
            "direct",
            "--json",
        ],
        0,
    );
    let reached = crate::asking::list(&found["value"]["reached"]);
    assert!(
        reached
            .iter()
            .any(|entry| entry["via"]["at"]["file"] == "pkg/user.py"),
        "{found}"
    );
}
