//! `change rewrite` of a Python file: the rewritten text is parsed again by the Python grammar that
//! the search used, so valid Python is planned and text that is not Python is refused, whatever
//! another language makes of it. An applied rewrite is verified by the pinned basedpyright, and is
//! refused before any write when that program cannot run.

use std::path::Path;

use serde_json::json;
use tempfile::TempDir;

use super::rewrite::{answer_of, rewrite_in};
use super::support::call;
use super::{edits, receipts};

/// A workspace that holds one Python file, `a.py`, with `source`.
fn python_workspace(source: &str) -> TempDir {
    let root = tempfile::tempdir().expect("a workspace");
    std::fs::write(root.path().join("a.py"), source).expect("the Python file");
    root
}

/// The bytes of `a.py`.
fn bytes(root: &Path) -> Vec<u8> {
    std::fs::read(root.join("a.py")).expect("the Python file")
}

const RETURNS_PRINT: &str = "def f(x):\n    return print(x)\n";

#[test]
fn a_valid_python_rewrite_is_planned_with_its_one_edit() {
    let root = python_workspace(RETURNS_PRINT);
    let state = tempfile::tempdir().expect("a state folder");
    let (code, planned) = rewrite_in(
        "python",
        root.path(),
        state.path(),
        "print($A)",
        "print($A, 1)",
        &[],
    );
    let ending = (code, &planned["kind"], &planned["value"]["effected"]);
    assert_eq!(
        ending,
        (Some(0), &json!("answered"), &json!("planned")),
        "{planned}"
    );
    assert_eq!(
        edits(&planned["value"]["plan"]["edits"]),
        ["a.py:2:12-20=print(x, 1)"]
    );
    assert_eq!(bytes(root.path()), RETURNS_PRINT.as_bytes());
}

#[test]
fn a_python_rewrite_that_only_typescript_reads_is_refused_as_not_parsed() {
    let source = "print(x)\n";
    let root = python_workspace(source);
    let state = tempfile::tempdir().expect("a state folder");
    let (code, answer) = rewrite_in(
        "python",
        root.path(),
        state.path(),
        "print($A)",
        "let y = print($A)",
        &[],
    );
    assert_eq!(code, Some(3), "{answer}");
    assert_eq!(
        answer["refusal"],
        json!({ "kind": "change_refused", "why": { "kind": "rewritten_not_parsed", "file": "a.py" } }),
        "{answer}"
    );
    assert_eq!(bytes(root.path()), source.as_bytes());
}

#[test]
fn an_applied_python_rewrite_without_the_pinned_basedpyright_is_refused_before_any_write() {
    let root = python_workspace(RETURNS_PRINT);
    let state = tempfile::tempdir().expect("a state folder");
    let empty = tempfile::tempdir().expect("a folder with no basedpyright");
    let output = call(
        root.path(),
        state.path(),
        &[
            "change",
            "rewrite",
            "--language",
            "python",
            "--pattern",
            "print($A)",
            "--replacement",
            "print($A, 1)",
            "--apply",
            "--json",
        ],
        None,
        &[("CODE_BELT_BASEDPYRIGHT_DIR", empty.path().to_path_buf())],
    );
    let (code, answer) = answer_of(&output);
    assert_eq!(code, Some(3), "{answer}");
    assert_eq!(
        answer["refusal"]["why"]["kind"],
        json!("check_not_run"),
        "{answer}"
    );
    assert_eq!(
        answer["refusal"]["why"]["check"],
        json!("basedpyright"),
        "{answer}"
    );
    assert_eq!(bytes(root.path()), RETURNS_PRINT.as_bytes());
    assert!(
        !receipts(state.path()).exists(),
        "a refused rewrite keeps no receipt"
    );
}

#[test]
#[ignore = "requires the private pinned basedpyright 1.40.3 program"]
fn an_applied_python_rewrite_is_verified_by_basedpyright() {
    let root = python_workspace(RETURNS_PRINT);
    let state = tempfile::tempdir().expect("a state folder");
    let (code, answer) = rewrite_in(
        "python",
        root.path(),
        state.path(),
        "print($A)",
        "print($A, 1)",
        &["--apply"],
    );
    super::assert_applied_and_verified(code, &answer, |by| by.ends_with("--level error"));
    assert_eq!(bytes(root.path()), b"def f(x):\n    return print(x, 1)\n");
}

/// Both kinds of link that a rename follows are asked for: the calls, and the methods of the
/// subclasses. Each server is sent only the requests that it has.
#[test]
#[ignore = "requires the private pinned basedpyright 1.40.3 program"]
fn an_applied_python_method_rename_reaches_the_overrides_and_their_calls() {
    let source = "class Base:\n    def run(self) -> int:\n        return 1\n\n\nclass Child(Base):\n    def run(self) -> int:\n        return super().run()\n\n\nChild().run()\n";
    let root = python_workspace(source);
    let state = tempfile::tempdir().expect("a state folder");
    let output = call(
        root.path(),
        state.path(),
        &[
            "change",
            "rename",
            "a.py#Base.run",
            "start",
            "--apply",
            "--json",
        ],
        None,
        &[],
    );
    let answer = serde_json::from_slice(&output.stdout).expect("one line of JSON");
    super::assert_applied_and_verified(output.status.code(), &answer, |by| {
        by.ends_with("--level error")
    });
    assert_eq!(
        String::from_utf8(bytes(root.path())).expect("UTF-8"),
        source.replace("run", "start")
    );
}

/// A type checker reads nothing in the branch of `if not TYPE_CHECKING:`, and no server knows a name
/// that the code puts together. The first is settled by its import, the second is named.
#[test]
#[ignore = "requires the private pinned basedpyright 1.40.3 program"]
fn a_python_rename_reaches_what_no_type_checker_reads_and_names_what_is_put_together() {
    let root = python_workspace("import pkg.old\n");
    let state = tempfile::tempdir().expect("a state folder");
    let old = "class _Old:\n    pass\n\n\ndef __getattr__(name):\n    return globals()[f\"_{name}\"]\n";
    let package = "import typing as t\n\nif not t.TYPE_CHECKING:\n\n    def __getattr__(name):\n        from .old import _Old\n\n        return _Old\n";
    std::fs::create_dir_all(root.path().join("pkg")).expect("a package");
    std::fs::write(root.path().join("pkg/old.py"), old).expect("a source");
    std::fs::write(root.path().join("pkg/__init__.py"), package).expect("a source");
    let rename = [
        "change",
        "rename",
        "pkg/old.py#_Old",
        "_New",
        "--apply",
        "--accept-gaps",
        "--json",
    ];
    let output = call(root.path(), state.path(), &rename, None, &[]);
    let answer: serde_json::Value = serde_json::from_slice(&output.stdout).expect("one line of JSON");
    let gaps = answer["coverage"]["gaps"].to_string();
    assert!(
        gaps.contains("puts a name together") && !gaps.contains("__init__.py"),
        "{answer}"
    );
    let after = std::fs::read_to_string(root.path().join("pkg/__init__.py")).expect("a source");
    assert_eq!(after, package.replace("_Old", "_New"));
}
