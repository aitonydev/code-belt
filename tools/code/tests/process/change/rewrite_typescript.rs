//! `change rewrite` on a TypeScript workspace that the compiler checks. The pattern `double($$$ARGS)`
//! matches `double()` with no argument bound, so that match is a gap that is named and left unwritten,
//! while the call with two arguments is rewritten. A rewrite that breaks the compiler is kept, and
//! `change recover` puts back every byte.

use std::path::Path;

use serde_json::Value;

use super::rewrite::{receipt_is_kept, recover_applied, rewrite_in};
use super::{assert_check_output, assert_failed_check, edits, receipts};
use crate::asking::{list, text};

/// Both parameters of `double` are optional, so `double()` is valid and the file is valid before a rewrite. Line 2 holds the call that is matched; line 3 holds the call with no argument.
const TS_LIB: &str = "export function double(a?: number, b?: number): number { return (a ?? 0) + (b ?? 0); }\nexport const sum = double(1, 2);\nexport const one = double();\n";

/// `change rewrite` of the TypeScript workspace, with a JSON answer: planned, or applied with `more`.
fn rewrite(root: &Path, state: &Path, replacement: &str, more: &[&str]) -> (Option<i32>, Value) {
    rewrite_in(
        "typescript",
        root,
        state,
        "double($$$ARGS)",
        replacement,
        more,
    )
}

/// The text of `src/lib.ts`.
fn lib_text(root: &Path) -> String {
    std::fs::read_to_string(root.join("src/lib.ts")).expect("the source of the workspace")
}

/// The workspace of one TypeScript file, with its compiler project.
fn workspace() -> tempfile::TempDir {
    crate::keys::workspace(&[("src/lib.ts", TS_LIB)], false)
}

#[test]
fn a_typescript_rewrite_plans_the_matched_call_and_names_the_call_with_no_argument_as_a_gap() {
    let root = workspace();
    let state = tempfile::tempdir().expect("a state folder");
    let (code, planned) = rewrite(root.path(), state.path(), "double($$$ARGS) + 0", &[]);
    assert_eq!(code, Some(2), "{planned}");
    assert_eq!(planned["kind"], "incomplete", "{planned}");
    assert_eq!(planned["value"]["effected"], "planned", "{planned}");
    assert_eq!(
        edits(&planned["value"]["plan"]["edits"]),
        ["src/lib.ts:2:20-32=double(1, 2) + 0"],
        "{planned}"
    );
    let gaps = list(&planned["coverage"]["gaps"]);
    assert_eq!(gaps.len(), 1, "{planned}");
    assert_eq!(gaps[0]["kind"], "search", "{planned}");
    assert_eq!(gaps[0]["gap"]["kind"], "no_verdict", "{planned}");
    assert!(
        text(&gaps[0]["gap"]["reason"]).contains("$ARGS is not bound by this match"),
        "{planned}"
    );
    assert_eq!(lib_text(root.path()), TS_LIB, "a plan writes nothing");
    assert!(!receipts(state.path()).exists(), "a plan keeps no receipt");
}

#[test]
fn an_applied_typescript_rewrite_passes_the_compiler_and_leaves_the_unbound_call_as_it_was() {
    let root = workspace();
    let state = tempfile::tempdir().expect("a state folder");
    let (code, applied) = rewrite(
        root.path(),
        state.path(),
        "double($$$ARGS) + 0",
        &["--apply"],
    );
    assert_eq!(
        code,
        Some(2),
        "the gap keeps the change incomplete: {applied}"
    );
    assert_eq!(applied["value"]["effected"], "applied", "{applied}");
    assert_eq!(
        applied["value"]["done"]["verification"]["kind"], "passed",
        "{applied}"
    );
    assert!(
        text(&applied["value"]["done"]["verification"]["by"]).starts_with("tsrs --fast "),
        "the preferred checker ran, with no fallback gap: {applied}"
    );
    let expected = TS_LIB.replacen("double(1, 2);", "double(1, 2) + 0;", 1);
    assert_eq!(
        lib_text(root.path()),
        expected,
        "only the matched call changed"
    );
    assert_eq!(list(&applied["coverage"]["gaps"]).len(), 1, "{applied}");
    let id = text(&applied["value"]["done"]["recovery"]["receipt"]);
    assert!(receipt_is_kept(state.path(), id));
}

#[test]
fn a_typescript_rewrite_that_breaks_the_compiler_is_incomplete_and_recover_puts_it_back() {
    let root = workspace();
    let state = tempfile::tempdir().expect("a state folder");
    let (code, applied) = rewrite(root.path(), state.path(), "missing($$$ARGS)", &["--apply"]);
    assert_failed_check(code, &applied);
    assert_check_output(&applied, "missing");
    assert!(
        lib_text(root.path()).contains("missing(1, 2)"),
        "the edit stays in the file"
    );
    let (code, recovered) = recover_applied(root.path(), state.path(), &applied);
    assert_eq!(code, Some(0), "{recovered}");
    assert_eq!(
        lib_text(root.path()),
        TS_LIB,
        "recovery puts back every byte"
    );
}

/// A workspace whose project has an error of its own before any rewrite, in a file that the
/// rewrite does not touch.
fn workspace_with_an_error_of_its_own() -> tempfile::TempDir {
    let broken = "export const old: number = \"a\";\n";
    crate::keys::workspace(&[("src/lib.ts", TS_LIB), ("src/broken.ts", broken)], false)
}

#[test]
fn a_rewrite_that_adds_no_error_to_a_project_that_has_one_is_verified_and_says_so() {
    let root = workspace_with_an_error_of_its_own();
    let state = tempfile::tempdir().expect("a state folder");
    let (_, applied) = rewrite(
        root.path(),
        state.path(),
        "double($$$ARGS) + 0",
        &["--apply"],
    );
    assert_eq!(applied["value"]["effected"], "applied", "{applied}");
    let verification = &applied["value"]["done"]["verification"];
    assert_eq!(verification["kind"], "passed", "{applied}");
    assert!(
        text(&verification["existing"]).contains("TS2322"),
        "the error that was there before is named: {applied}"
    );
}

#[test]
fn a_rewrite_that_adds_an_error_to_a_project_that_has_one_fails_with_the_added_error_only() {
    let root = workspace_with_an_error_of_its_own();
    let state = tempfile::tempdir().expect("a state folder");
    let (code, applied) = rewrite(root.path(), state.path(), "missing($$$ARGS)", &["--apply"]);
    assert_failed_check(code, &applied);
    let output = text(&applied["value"]["done"]["verification"]["output"]);
    assert!(output.contains("missing"), "the added error: {output}");
    assert!(
        !output.contains("broken.ts"),
        "the old error is not repeated: {output}"
    );
}

#[test]
fn a_project_whose_listing_ends_with_an_error_status_is_still_listed_and_checked() {
    let root = workspace();
    // The compiler lists the files of this project and exits 1: its `types` name a package that is
    // not installed, an error of the configuration and of no file.
    let project = r#"{ "compilerOptions": { "strict": true, "target": "es2022", "module": "esnext", "moduleResolution": "bundler", "noEmit": true, "types": ["not-installed"] }, "include": ["src"] }"#;
    std::fs::write(root.path().join("tsconfig.json"), project).expect("a project");
    let state = tempfile::tempdir().expect("a state folder");
    let (code, applied) = rewrite(
        root.path(),
        state.path(),
        "double($$$ARGS) + 0",
        &["--apply"],
    );
    assert_ne!(code, Some(3), "the listing was refused: {applied}");
    assert_eq!(applied["value"]["effected"], "applied", "{applied}");
    let verification = &applied["value"]["done"]["verification"];
    assert_eq!(
        verification["kind"], "not_run",
        "a compiler that stopped at the configuration before the change too did not check the files: {applied}"
    );
    assert!(
        text(&verification["reason"]).contains("TS2688"),
        "{applied}"
    );
}
