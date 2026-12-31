//! The packages that the check of a Rust change selects, in workspaces that Cargo reads.

use std::collections::BTreeSet;
use std::path::PathBuf;

use code_contract::WorkspacePath;

use super::super::check::{Check, Unverified};
use super::super::compiler_output::Output;
use super::flags;
use crate::Ending;
use crate::provider::Language;

/// A manifest of the package `name` and the lines that declare what it depends on.
fn manifest(name: &str, rest: &str) -> String {
    format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\nedition = \"2024\"\n{rest}")
}

/// A folder that holds the project of `files`, and its real path.
fn project(files: &[(&str, String)]) -> (tempfile::TempDir, PathBuf) {
    let folder = tempfile::tempdir().expect("a project folder");
    let root = folder.path().canonicalize().expect("its real path");
    for (name, text) in files {
        let path = root.join(name);
        std::fs::create_dir_all(path.parent().expect("a folder")).expect("its folder");
        std::fs::write(path, text).expect("a project file");
    }
    (folder, root)
}

fn paths(files: &[&str]) -> BTreeSet<WorkspacePath> {
    files
        .iter()
        .map(|file| WorkspacePath::parse(file).expect("a path of the workspace"))
        .collect()
}

/// The selection over a change of `touched` in the project of `files`.
fn selected(files: &[(&str, String)], touched: &[&str]) -> Vec<String> {
    let (_folder, root) = project(files);
    let flags = flags(&root, &paths(touched), &|| false).unwrap_or_else(|_| panic!("the packages must be selected"));
    flags.into_iter().filter(|word| word != "-p").collect()
}

fn names(flags: &[String]) -> BTreeSet<&str> {
    flags.iter().map(String::as_str).collect()
}

/// `app` reaches `base` through `bridge`, which is no member, `shell` only tests with it, and `web`
/// stands alone but compiles a file of `shell`.
fn virtual_workspace() -> Vec<(&'static str, String)> {
    let base = "[dependencies]\nbase = { path = \"../base\" }\n";
    vec![
        (
            "Cargo.toml",
            "[workspace]\nmembers = [\"base\", \"app\", \"shell\", \"web\", \"alone\"]\nexclude = [\"bridge\"]\nresolver = \"2\"\n".to_owned(),
        ),
        ("README.md", "a project\n".to_owned()),
        ("base/Cargo.toml", manifest("base", "")),
        ("base/src/lib.rs", String::new()),
        ("bridge/Cargo.toml", manifest("bridge", base)),
        ("bridge/src/lib.rs", String::new()),
        ("app/Cargo.toml", manifest("app", "[dependencies]\nbridge = { path = \"../bridge\" }\n")),
        ("app/src/lib.rs", String::new()),
        ("shell/Cargo.toml", manifest("shell", &base.replace("[dependencies]", "[dev-dependencies]"))),
        ("shell/src/lib.rs", "mod shared;\n".to_owned()),
        ("shell/src/shared.rs", String::new()),
        ("web/Cargo.toml", manifest("web", "")),
        ("web/src/lib.rs", "#[path = \"../../shell/src/shared.rs\"]\nmod shared;\n".to_owned()),
        ("alone/Cargo.toml", manifest("alone", "")),
        ("alone/src/lib.rs", String::new()),
    ]
}

#[test]
fn a_change_of_a_leaf_checks_that_package_alone() {
    let chosen = selected(&virtual_workspace(), &["alone/src/lib.rs"]);
    assert_eq!(chosen, ["alone@0.1.0"]);
}

#[test]
fn a_change_of_a_package_checks_each_member_that_depends_on_it_through_any_package() {
    let chosen = selected(&virtual_workspace(), &["base/src/lib.rs"]);
    assert_eq!(
        names(&chosen),
        BTreeSet::from(["app@0.1.0", "base@0.1.0", "shell@0.1.0"])
    );
}

#[test]
fn a_change_of_a_file_that_another_package_compiles_by_its_path_checks_both() {
    let chosen = selected(&virtual_workspace(), &["shell/src/shared.rs"]);
    assert_eq!(names(&chosen), BTreeSet::from(["shell@0.1.0", "web@0.1.0"]));
}

#[test]
fn a_change_that_can_reach_every_package_checks_the_workspace_as_it_is_named() {
    let project = virtual_workspace();
    for touched in [
        "alone/Cargo.toml",
        "Cargo.lock",
        ".cargo/config.toml",
        "rust-toolchain.toml",
        "README.md",
        "bridge/src/lib.rs",
    ] {
        let chosen = selected(&project, &["alone/src/lib.rs", touched]);
        assert_eq!(chosen, [""; 0], "{touched}");
    }
}

/// A root package that does not depend on the other member, which Cargo then leaves out of a
/// command with no package selection.
fn rooted_workspace(root: &str) -> Vec<(&'static str, String)> {
    let member = "[workspace]\nmembers = [\"extra\"]\n";
    vec![
        ("Cargo.toml", manifest("root", &format!("{member}{root}"))),
        ("src/lib.rs", String::new()),
        ("extra/Cargo.toml", manifest("extra", "")),
        ("extra/src/lib.rs", String::new()),
    ]
}

#[test]
fn a_member_that_the_plain_command_leaves_out_is_selected() {
    let chosen = selected(&rooted_workspace(""), &["extra/src/lib.rs"]);
    assert_eq!(chosen, ["extra@0.1.0"]);
    let chosen = selected(&rooted_workspace(""), &["extra/Cargo.toml"]);
    assert_eq!(chosen, ["--workspace"]);
    let chosen = selected(&rooted_workspace(""), &["src/lib.rs"]);
    assert_eq!(chosen, [""; 0]);
}

#[test]
fn a_package_replaced_by_a_folder_checks_every_member() {
    let project = rooted_workspace("[patch.crates-io]\nextra = { path = \"extra\" }\n");
    assert_eq!(selected(&project, &["extra/src/lib.rs"]), ["--workspace"]);
}

#[test]
fn a_project_that_cargo_cannot_read_keeps_the_command_as_it_is() {
    let project = [
        ("Cargo.toml", "[package".to_owned()),
        ("src/lib.rs", String::new()),
    ];
    assert_eq!(selected(&project, &["src/lib.rs"]), [""; 0]);
}

const USES: &str = "pub fn uses() -> u8 {\n    base::extra()\n}\n";

/// `lone` uses an item of `base` that only `other` turns on, so it compiles with the whole
/// workspace and not alone.
fn unified_workspace() -> Vec<(&'static str, String)> {
    let base = "[dependencies]\nbase = { path = \"../base\" }\n";
    let turned_on = "[dependencies]\nbase = { path = \"../base\", features = [\"extra\"] }\n";
    vec![
        (
            "Cargo.toml",
            "[workspace]\nmembers = [\"base\", \"lone\", \"other\"]\nresolver = \"2\"\n".to_owned(),
        ),
        (
            "base/Cargo.toml",
            manifest("base", "[features]\nextra = []\n"),
        ),
        (
            "base/src/lib.rs",
            "#[cfg(feature = \"extra\")]\npub fn extra() -> u8 {\n    1\n}\n".to_owned(),
        ),
        ("lone/Cargo.toml", manifest("lone", base)),
        ("lone/src/lib.rs", USES.to_owned()),
        ("other/Cargo.toml", manifest("other", turned_on)),
        ("other/src/lib.rs", String::new()),
    ]
}

#[test]
fn an_error_that_a_package_has_only_alone_was_there_before_the_change() {
    let (_folder, root) = project(&unified_workspace());
    let stop = || false;
    let mut check = Check::without_compiler(&stop);
    let words = "cargo check --offline --quiet --all-targets --message-format=json";
    check.commands = vec![words.split(' ').map(str::to_owned).collect()];
    check.environment = vec![("CARGO_TARGET_DIR", root.join("target").into_os_string())];
    check.output = Output::of(Language::Rust);
    let check = check
        .covering(&root, &paths(&["lone/src/lib.rs"]))
        .unwrap_or_else(|_| panic!("the packages must be selected"))
        .measured(&root, None);
    assert!(
        check.description().ends_with(" -p lone@0.1.0"),
        "{}",
        check.description()
    );

    let change = |text: String| std::fs::write(root.join("lone/src/lib.rs"), text).expect("the change");
    change(format!("// moved down\n{USES}"));
    let note = check.verify(&root).ok().flatten();
    assert!(note.is_some_and(|note| note.contains("failed before the change")));

    change(format!("{USES}pub fn lost() {{\n    gone();\n}}\n"));
    let Err(Unverified::Failed(Ending::Refused(refusal))) = check.verify(&root) else {
        panic!("an added error must fail the check");
    };
    assert!(refusal.to_string().contains("gone"), "{refusal}");
}
