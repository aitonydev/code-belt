//! One rust-analyzer serves the worktrees of a repository, and each worktree still gets its own
//! answers. The two folders differ in one source file, so an answer from the wrong tree is seen.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use ait_core::Outcome;
use code_contract::Refs;
use tempfile::TempDir;

use super::super::Servers;
use super::super::family::Tree;
use crate::session::Budget;
use crate::{Admission, Code, SessionPolicy};

fn write(root: &Path, file: &str, text: &str) {
    let file = root.join(file);
    std::fs::create_dir_all(file.parent().expect("a folder")).expect("the folder");
    std::fs::write(file, text).expect("the file");
}

fn tree(files: &[(&str, &str)]) -> TempDir {
    let root = tempfile::tempdir().expect("a worktree");
    for (file, text) in files {
        write(root.path(), file, text);
    }
    root
}

const MANIFEST: &str = "[package]\nname = \"one\"\nversion = \"0.1.0\"\nedition = \"2024\"\n[workspace]\n";
const LOCK: &str = "version = 4\n\n[[package]]\nname = \"one\"\nversion = \"0.1.0\"\n";
pub(super) const ONE_CALL: &str = "mod other;\nfn helper() {}\npub fn first() { helper(); }\n";

pub(super) fn crate_with(source: &str) -> TempDir {
    tree(&[
        ("Cargo.toml", MANIFEST),
        ("Cargo.lock", LOCK),
        ("src/lib.rs", source),
        ("src/other.rs", ""),
    ])
}

pub(super) fn of(root: &TempDir, servers: &Arc<Servers>) -> Code {
    Code::open(&Admission { workspace: root.path().to_path_buf(), sessions: SessionPolicy::Call })
        .expect("the worktree opens")
        .sharing(Arc::clone(servers))
}

pub(super) fn helper() -> Refs {
    serde_json::from_value(serde_json::json!({ "target": { "kind": "symbol", "file": "src/lib.rs", "name": ["helper"] } }))
        .expect("a question")
}

pub(super) fn calls_of_helper(code: &Code) -> usize {
    match code.refs(&helper(), || false) {
        Outcome::Answered { value, .. } => value.references.len(),
        other => panic!("{other:?}"),
    }
}

#[test]
fn worktrees_share_one_server_and_each_gets_its_own_answers() {
    let servers = Servers::of_the_keeper(4);
    let home = crate_with(ONE_CALL);
    let other = crate_with(&format!(
        "// moved down a line\n{ONE_CALL}pub fn second() {{ helper(); helper(); }}\n"
    ));
    write(
        other.path(),
        "src/lib.rs",
        &format!(
            "mod added;\n{}",
            std::fs::read_to_string(other.path().join("src/lib.rs")).expect("source")
        ),
    );
    write(
        other.path(),
        "src/added.rs",
        "pub fn third() { super::helper(); }\n",
    );
    let (first, second) = (of(&home, &servers), of(&other, &servers));

    assert_eq!(calls_of_helper(&first), 1);
    assert_eq!(
        calls_of_helper(&second),
        4,
        "a module that only this worktree has counts here"
    );
    assert_eq!(
        calls_of_helper(&first),
        1,
        "and not in the home of the server"
    );
    assert!(servers.serves(first.workspace()));
    assert!(
        !servers.serves(second.workspace()),
        "the second worktree started no server"
    );

    changes_reach_only_their_own_worktree(&home, &other, &first, &second, &servers);
}

fn changes_reach_only_their_own_worktree(home: &TempDir, other: &TempDir, first: &Code, second: &Code, servers: &Servers) {
    write(home.path(), "src/lib.rs", "mod other;\nfn helper() {}\n");
    assert_eq!(
        calls_of_helper(second),
        4,
        "an edit in the home does not reach the other worktree"
    );
    assert_eq!(calls_of_helper(first), 0);

    write(
        other.path(),
        "Cargo.toml",
        &format!("{MANIFEST}[features]\nextra = []\n"),
    );
    assert_eq!(calls_of_helper(second), 4);
    assert!(
        servers.serves(second.workspace()),
        "another manifest needs a server of its own"
    );

    servers.stop(
        Some(first.workspace()),
        Budget::after(Duration::from_secs(10)),
    );
    assert!(
        !servers.serves(home.path()),
        "a worktree that ends takes its server along"
    );
}

fn family(files: &[(&str, &str)]) -> blake3::Hash {
    let root = tree(files);
    Tree::read(root.path(), &|| false)
        .expect("a Cargo project")
        .family
}

const WORKSPACE: [(&str, &str); 9] = [
    (
        "Cargo.toml",
        "[workspace]\nmembers = [\"app\", \"derive\", \"grammar\", \"plain\"]\n[workspace.dependencies]\nmaker = { package = \"grammar\", path = \"grammar\" }\n",
    ),
    (
        "app/Cargo.toml",
        "[package]\nname = \"app\"\n[dependencies]\nplain = { path = \"../plain\" }\n[build-dependencies]\nmaker = { workspace = true }\n",
    ),
    ("app/build.rs", "fn main() {}\n"),
    ("app/src/lib.rs", ""),
    (
        "derive/Cargo.toml",
        "[package]\nname = \"derive\"\n[lib]\nproc-macro = true\n",
    ),
    ("derive/src/lib.rs", ""),
    ("grammar/Cargo.toml", "[package]\nname = \"grammar\"\n"),
    ("grammar/src/lib.rs", ""),
    ("plain/Cargo.toml", "[package]\nname = \"plain\"\n"),
];

/// The family of the workspace with one file written, or added.
fn with(file: &'static str, text: &'static str) -> blake3::Hash {
    let mut files: Vec<(&str, &str)> = WORKSPACE
        .into_iter()
        .filter(|(name, _)| *name != file)
        .collect();
    files.push((file, text));
    family(&files)
}

#[test]
fn only_what_decides_the_build_separates_worktrees() {
    let same = family(&WORKSPACE);
    for (file, text) in [
        ("app/src/lib.rs", "pub fn edited() {}\n"),
        ("app/src/added.rs", "pub fn added() {}\n"),
        ("README.md", "words\n"),
    ] {
        assert_eq!(
            with(file, text),
            same,
            "{file} leaves the worktrees together"
        );
    }
    for (file, text) in [
        (
            "plain/Cargo.toml",
            "[package]\nname = \"plain\"\n[features]\nextra = []\n",
        ),
        ("app/build.rs", "fn main() { println!(); }\n"),
        ("derive/src/lib.rs", "// a macro that writes other code\n"),
        (
            "grammar/src/lib.rs",
            "// used by a build script, under another name\n",
        ),
        ("app/tests/added.rs", "#[test]\nfn runs() {}\n"),
        ("rust-toolchain.toml", "[toolchain]\nchannel = \"1.90\"\n"),
        (".cargo/config.toml", "[build]\n"),
    ] {
        assert_ne!(with(file, text), same, "{file} separates the worktrees");
    }
}
