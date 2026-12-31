//! `change move` of a file within its folder: the language server repairs what names its module
//! (rust-analyzer, basedpyright; a Go import names the folder), Code Belt repairs the path of a Rust
//! `include_str!`, and the project check verifies it.

use std::fs;
use std::path::Path;

use serde_json::{Value, json};

use super::support::{stand_in_black, stand_in_isort, stand_in_ruff};
use super::{call, receipts};

const LIB: &str = "mod old_name;\n\npub use old_name::value;\n\npub const SOURCE: &str = include_str!(\"../src/old_name.rs\");\n\npub fn twice() -> u32 {\n    old_name::value() * 2\n}\n";
const MODULE: &str = "pub fn value() -> u32 {\n    1\n}\n";

/// A crate with no dependencies whose root declares the module `old_name`.
fn crate_root() -> tempfile::TempDir {
    let root = tempfile::tempdir().expect("a crate");
    let manifest = "[package]\nname = \"moved\"\nversion = \"0.1.0\"\nedition = \"2024\"\n";
    fs::write(root.path().join("Cargo.toml"), manifest).expect("the manifest");
    let lock = "version = 4\n\n[[package]]\nname = \"moved\"\nversion = \"0.1.0\"\n";
    fs::write(root.path().join("Cargo.lock"), lock).expect("the lock file");
    fs::create_dir_all(root.path().join("src/nested")).expect("the source folder");
    fs::write(root.path().join("src/lib.rs"), LIB).expect("the crate root");
    fs::write(root.path().join("src/old_name.rs"), MODULE).expect("the module");
    root
}

fn moved(root: &Path, state: &Path, to: &str) -> (Option<i32>, Value) {
    let output = call(
        root,
        state,
        &["change", "move", "src/old_name.rs", to, "--apply", "--json"],
        None,
        &[],
    );
    (
        output.status.code(),
        serde_json::from_slice(&output.stdout).expect("one line of JSON"),
    )
}

#[test]
fn a_rust_file_move_repairs_its_module_paths_and_passes_the_check() {
    let root = crate_root();
    let state = tempfile::tempdir().expect("a state folder");
    let (code, answer) = moved(root.path(), state.path(), "src/new_name.rs");
    super::assert_applied_and_verified(code, &answer, |by| by.starts_with("cargo check"));
    let lib = fs::read_to_string(root.path().join("src/lib.rs")).expect("the crate root");
    assert_eq!(lib, LIB.replace("old_name", "new_name"));
    assert_eq!(
        fs::read_to_string(root.path().join("src/new_name.rs")).expect("the moved module"),
        MODULE
    );
    assert!(!root.path().join("src/old_name.rs").exists());
    assert!(
        receipts(state.path()).exists(),
        "an applied move keeps its receipt"
    );
}

#[test]
fn a_rust_file_move_to_another_folder_is_refused_before_any_write() {
    let root = crate_root();
    let state = tempfile::tempdir().expect("a state folder");
    let (code, answer) = moved(root.path(), state.path(), "src/nested/old_name.rs");
    assert_eq!(code, Some(3), "{answer}");
    assert_eq!(
        answer["refusal"]["why"]["kind"],
        json!("malformed_plan"),
        "{answer}"
    );
    assert_eq!(
        fs::read_to_string(root.path().join("src/lib.rs")).expect("the crate root"),
        LIB
    );
    assert!(
        !receipts(state.path()).exists(),
        "a refused move keeps no receipt"
    );
}

fn project(files: &[(&str, &str)]) -> tempfile::TempDir {
    let root = tempfile::tempdir().expect("a project");
    for (name, text) in files {
        let path = root.path().join(name);
        fs::create_dir_all(path.parent().expect("a folder")).expect("the folder");
        fs::write(path, text).expect("a project file");
    }
    root
}

fn moved_from(root: &Path, state: &Path, from: &str, to: &str) -> (Option<i32>, Value) {
    let output = call(
        root,
        state,
        &["change", "move", from, to, "--apply", "--json"],
        None,
        &[],
    );
    (
        output.status.code(),
        serde_json::from_slice(&output.stdout).expect("one line of JSON"),
    )
}

#[test]
#[ignore = "requires the private pinned basedpyright 1.40.3 program"]
fn a_python_module_move_repairs_its_imports_and_passes_basedpyright() {
    let user = "from .old_name import value\nfrom pkg import old_name\n\nTWICE = value() + old_name.value()\n";
    let outside = "from .pkg.old_name import value\n\nONE = value()\n";
    let root = project(&[
        (
            "pyproject.toml",
            "[project]\nname = \"pkg\"\nversion = \"0\"\n",
        ),
        ("pkg/__init__.py", ""),
        ("pkg/old_name.py", "def value() -> int:\n    return 1\n"),
        ("pkg/user.py", user),
        ("__init__.py", ""),
        ("outside.py", outside),
    ]);
    let state = tempfile::tempdir().expect("a state folder");
    let (code, answer) = moved_from(
        root.path(),
        state.path(),
        "pkg/old_name.py",
        "pkg/new_name.py",
    );
    super::assert_applied_and_verified(code, &answer, |by| by.ends_with("--level error"));
    assert_eq!(
        fs::read_to_string(root.path().join("pkg/user.py")).expect("the importer"),
        user.replace("old_name", "new_name")
    );
    assert_eq!(
        fs::read_to_string(root.path().join("outside.py")).expect("the importer above the package"),
        outside.replace("old_name", "new_name")
    );
    assert!(!root.path().join("pkg/old_name.py").exists());
}

/// Ruff takes a module for this project's own only when it finds it on disk, and it does not find a
/// module at its new name before the move.
#[test]
#[ignore = "requires the private pinned basedpyright 1.40.3 program and Ruff"]
fn a_python_move_leaves_the_imports_sorted_as_they_will_be_after_it() {
    let user = "import sys\n\nimport pkg\nfrom pkg.parts._base import value\n\nprint(sys.path, pkg, value)\n";
    let settings = "[project]\nname = \"pkg\"\nversion = \"0\"\n\n[tool.ruff]\nsrc = [\"src\"]\n";
    let files = [
        ("pyproject.toml", settings),
        ("src/pkg/__init__.py", ""),
        ("src/pkg/parts/__init__.py", ""),
        ("src/pkg/parts/_base.py", "value = 1\n"),
        ("tests/test_user.py", user),
    ];
    for (from, to, old, new) in [
        (
            "src/pkg/parts/_base.py",
            "src/pkg/parts/_helpers.py",
            "_base",
            "_helpers",
        ),
        ("src/pkg/parts", "src/pkg/pieces", "parts", "pieces"),
    ] {
        let root = project(&files);
        let state = tempfile::tempdir().expect("a state folder");
        let (code, answer) = moved_from(root.path(), state.path(), from, to);
        super::assert_applied_and_verified(code, &answer, |by| by.ends_with("--level error"));
        assert_eq!(
            fs::read_to_string(root.path().join("tests/test_user.py")).expect("the importer"),
            user.replace(old, new),
            "{to}"
        );
        assert!(!root.path().join(from).exists(), "{from}");
    }
}

#[test]
#[ignore = "requires the private pinned basedpyright 1.40.3 program"]
fn a_python_move_keeps_the_order_of_the_isort_of_the_project() {
    let user = "from pkg.base import value\nfrom pkg.mid import other\n\nprint(value, other)\n";
    let root = project(&[
        (
            "pyproject.toml",
            "[project]\nname = \"pkg\"\nversion = \"0\"\n\n[tool.isort]\n",
        ),
        ("src/pkg/__init__.py", ""),
        ("src/pkg/base.py", "value = 1\n"),
        ("src/pkg/mid.py", "other = 2\n"),
        ("tests/test_user.py", user),
    ]);
    stand_in_isort(root.path());
    let state = tempfile::tempdir().expect("a state folder");
    let (code, answer) = moved_from(
        root.path(),
        state.path(),
        "src/pkg/base.py",
        "src/pkg/top.py",
    );
    super::assert_applied_and_verified(code, &answer, |by| by.ends_with("--level error"));
    assert_eq!(
        fs::read_to_string(root.path().join("tests/test_user.py")).expect("the importer"),
        "from pkg.mid import other\nfrom pkg.top import value\n\nprint(value, other)\n",
    );
}

/// Moves `pkg/base.py` of a project whose `pyproject.toml` also holds `settings`, with the
/// stand-in formatters that `installs` writes, and gives the two importers as they are then: one
/// that the formatter had laid out, and one that it had not.
fn moved_in_a_formatted_project(settings: &str, installs: &[fn(&Path)]) -> [String; 2] {
    let manifest = format!("[project]\nname = \"pkg\"\nversion = \"0\"\n{settings}");
    let root = project(&[
        ("pyproject.toml", manifest.as_str()),
        ("pkg/__init__.py", ""),
        ("pkg/base.py", "value = 1\n"),
        ("tidy.py", "import pkg.base\n\nprint(pkg.base.value)\n"),
        (
            "loose.py",
            "import pkg.base\n\nprint(pkg.base.value)\nprint(\"more than fifteen characters\")\n",
        ),
    ]);
    for install in installs {
        install(root.path());
    }
    let state = tempfile::tempdir().expect("a state folder");
    let (code, answer) = moved_from(
        root.path(),
        state.path(),
        "pkg/base.py",
        "pkg/foundation.py",
    );
    super::assert_applied_and_verified(code, &answer, |by| by.ends_with("--level error"));
    ["tidy.py", "loose.py"].map(|file| fs::read_to_string(root.path().join(file)).expect("the importer"))
}

/// The settings that ask for `ruff format`.
const RUFF_FORMAT: &str = "\n[tool.ruff.format]\n";

/// The importer that no formatter had laid out, after the move.
const LOOSE_MOVED: &str = "import pkg.foundation\n\nprint(pkg.foundation.value)\nprint(\"more than fifteen characters\")\n";

#[test]
#[ignore = "requires the private pinned basedpyright 1.40.3 program"]
fn a_python_move_keeps_the_layout_of_the_files_that_the_black_of_the_project_had_laid_out() {
    let [tidy, loose] = moved_in_a_formatted_project("", &[stand_in_black]);
    assert_eq!(
        tidy,
        "import pkg.foundation\n\nprint(\n    pkg.foundation.value\n)\n"
    );
    assert_eq!(loose, LOOSE_MOVED);
}

#[test]
#[ignore = "requires the private pinned basedpyright 1.40.3 program"]
fn a_python_move_in_a_ruff_project_keeps_ruffs_layout_of_the_files_that_had_it() {
    let [tidy, loose] = moved_in_a_formatted_project(RUFF_FORMAT, &[stand_in_ruff, stand_in_black]);
    assert_eq!(
        tidy,
        "import pkg.foundation\n\nprint(\n    pkg.foundation.value,\n)\n"
    );
    assert_eq!(loose, LOOSE_MOVED);
}

#[test]
#[ignore = "requires the private pinned basedpyright 1.40.3 program"]
fn a_python_move_in_a_ruff_project_without_its_ruff_leaves_the_edits_as_they_are() {
    let [tidy, loose] = moved_in_a_formatted_project(RUFF_FORMAT, &[stand_in_black]);
    assert_eq!(
        tidy,
        "import pkg.foundation\n\nprint(pkg.foundation.value)\n"
    );
    assert_eq!(loose, LOOSE_MOVED);
}

#[test]
#[ignore = "requires the private pinned basedpyright 1.40.3 program"]
fn a_move_that_takes_a_django_tag_library_away_writes_nothing_and_names_each_load() {
    let root = project(&[
        (
            "pyproject.toml",
            "[project]\nname = \"app\"\nversion = \"0\"\n",
        ),
        ("app/__init__.py", ""),
        ("app/templatetags/__init__.py", ""),
        ("app/templatetags/account.py", "value = 1\n"),
        ("app/templates/a.html", "<p>\n{% load account %}\n"),
    ]);
    let state = tempfile::tempdir().expect("a state folder");
    let (code, answer) = moved_from(
        root.path(),
        state.path(),
        "app/templatetags/account.py",
        "app/templatetags/accounts.py",
    );
    assert_eq!(code, Some(2), "{answer}");
    let said = answer.to_string();
    assert!(
        said.contains("app/templates/a.html") && said.contains("tag library `account`"),
        "{said}"
    );
    assert!(root.path().join("app/templatetags/account.py").is_file());
}

#[test]
#[ignore = "requires the Go toolchain and gopls on PATH, which the repository does not pin"]
fn a_go_file_move_in_its_folder_needs_no_edit_and_compiles_without_running_test_main() {
    let main = "package main\n\nfunc main() { _ = value() }\n";
    let root = project(&[
        ("go.mod", "module moved\n\ngo 1.22\n"),
        ("main.go", main),
        (
            "old_name.go",
            "package main\n\nfunc value() int { return 1 }\n",
        ),
        (
            "main_test.go",
            "package main\n\nimport (\n\t\"os\"\n\t\"testing\"\n)\n\nfunc TestMain(m *testing.M) {\n\t_ = os.WriteFile(\"started\", nil, 0o600)\n\tos.Exit(1)\n}\n",
        ),
    ]);
    let state = tempfile::tempdir().expect("a state folder");
    let (code, answer) = moved_from(root.path(), state.path(), "old_name.go", "new_name.go");
    super::assert_applied_and_verified(code, &answer, |by| by.starts_with("go test"));
    assert_eq!(
        fs::read_to_string(root.path().join("main.go")).expect("main"),
        main
    );
    assert!(root.path().join("new_name.go").exists());
    assert!(!root.path().join("started").exists(), "TestMain ran");
}

#[test]
fn a_go_move_that_changes_a_build_constraint_is_refused_before_any_write() {
    let root = project(&[
        ("go.mod", "module moved\n\ngo 1.22\n"),
        ("value.go", "package main\n"),
    ]);
    let state = tempfile::tempdir().expect("a state folder");
    for to in ["value_test.go", "value_linux.go"] {
        let (code, answer) = moved_from(root.path(), state.path(), "value.go", to);
        assert_eq!(code, Some(3), "{answer}");
        assert_eq!(
            answer["refusal"]["why"]["kind"],
            json!("malformed_plan"),
            "{answer}"
        );
    }
    assert!(root.path().join("value.go").exists());
    assert!(
        !receipts(state.path()).exists(),
        "a refused move keeps no receipt"
    );
}

#[test]
fn a_java_move_to_another_package_with_a_new_name_too_is_refused_before_any_write() {
    let files = [
        ("src/a/Old.java", "package a;\n\nclass Old {}\n"),
        ("src/b/Other.java", "package b;\n\nclass Other {}\n"),
    ];
    let cases = [
        ("src/b/New.java", "malformed_plan", "one at a time"),
        ("src/a/Old.kt", "malformed_plan", "same extension"),
    ];
    for (to, kind, reason) in cases {
        let root = project(&files);
        let state = tempfile::tempdir().expect("a state folder");
        let (code, answer) = moved_from(root.path(), state.path(), "src/a/Old.java", to);
        assert_eq!(code, Some(3), "{to}: {answer}");
        assert_eq!(
            answer["refusal"]["why"]["kind"],
            json!(kind),
            "{to}: {answer}"
        );
        assert!(answer.to_string().contains(reason), "{to}: {answer}");
        let text = fs::read_to_string(root.path().join("src/a/Old.java")).expect("the file stays");
        assert_eq!(text, files[0].1);
    }
}

#[test]
fn a_rust_module_folder_move_repairs_its_paths_leaves_no_empty_folder_and_can_be_put_back() {
    let root = crate_root();
    let state = tempfile::tempdir().expect("a state folder");
    let at = |path: &str| root.path().join(path);
    // Git lists no empty folder, and one that stays would keep the old folder there.
    fs::create_dir_all(at("src/shapes/deep/unused")).expect("the module folder");
    let lib = "mod shapes;\n\npub const TEXT: &str = include_str!(\"shapes/deep/text.md\");\n\npub fn area() -> u32 {\n    shapes::area() + shapes::deep::side()\n}\n";
    let files = [
        ("src/lib.rs", lib),
        (
            "src/shapes/mod.rs",
            "pub mod deep;\n\npub fn area() -> u32 {\n    crate::shapes::deep::side()\n}\n",
        ),
        (
            "src/shapes/deep/mod.rs",
            "pub fn side() -> u32 {\n    1\n}\n",
        ),
        ("src/shapes/deep/text.md", "text\n"),
    ];
    for (file, text) in files {
        fs::write(at(file), text).expect("a file of the module");
    }
    let (code, answer) = moved_from(root.path(), state.path(), "src/shapes", "src/figures");
    super::assert_applied_and_verified(code, &answer, |by| by.starts_with("cargo check"));
    assert_eq!(
        fs::read_to_string(at("src/lib.rs")).expect("the crate root"),
        lib.replace("shapes", "figures")
    );
    assert_eq!(
        fs::read_to_string(at("src/figures/mod.rs")).expect("the moved module"),
        files[1].1.replace("shapes", "figures")
    );
    assert!(!at("src/shapes").exists(), "no empty folder is left");
    let receipt = answer["value"]["done"]["recovery"]["receipt"]
        .as_str()
        .expect("a receipt");
    let back = call(
        root.path(),
        state.path(),
        &["change", "recover", receipt, "--json"],
        None,
        &[],
    );
    assert_eq!(back.status.code(), Some(0), "{back:?}");
    for (file, text) in files {
        assert_eq!(
            fs::read_to_string(at(file)).expect("the file is back"),
            text
        );
    }
    assert!(!at("src/figures").exists());
}

#[test]
fn a_folder_with_a_file_that_is_no_text_or_a_destination_inside_it_is_refused_before_any_write() {
    let root = crate_root();
    let state = tempfile::tempdir().expect("a state folder");
    fs::write(root.path().join("src/nested/logo.png"), [0xff, 0xd8, 0x00]).expect("an image");
    for (to, reason) in [
        ("src/other", "src/nested/logo.png stays behind"),
        ("src/nested/deep", "inside it"),
        ("src/lib.rs", "already exists"),
    ] {
        let (code, answer) = moved_from(root.path(), state.path(), "src/nested", to);
        assert_eq!(code, Some(3), "{to}: {answer}");
        assert!(answer.to_string().contains(reason), "{to}: {answer}");
        assert!(root.path().join("src/nested/logo.png").exists());
    }
}
