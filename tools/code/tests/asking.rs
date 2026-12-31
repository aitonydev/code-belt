//! What the tiers of Code Belt share: one call of the built executable with the language server
//! that the repository pins, and the reading of an answer. The process tier asks on fixtures and
//! small cases, and the acceptance tier on a copy of a real repository.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::Value;

/// The root of the repository that this run tests. Cargo names the folder of the crate when the
/// test runs; the folder that the compiler saw can be another copy of the repository.
pub(crate) fn workspace_root() -> PathBuf {
    PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").expect("cargo runs this test"))
        .ancestors()
        .nth(2)
        .expect("the root of the repository")
        .to_path_buf()
}

pub(crate) fn binary() -> PathBuf {
    binary_from(|name| std::env::var_os(name))
}

fn binary_from(read: impl Fn(&str) -> Option<std::ffi::OsString>) -> PathBuf {
    read("CARGO_BIN_EXE_code-belt")
        .or_else(|| read("NEXTEST_BIN_EXE_code-belt"))
        .map_or_else(
            || PathBuf::from(env!("CARGO_BIN_EXE_code-belt")),
            PathBuf::from,
        )
}

#[test]
fn the_binary_path_honors_runtime_relocation_before_the_compiled_path() {
    for (cargo, nextest, expected) in [
        (Some("/cargo/code"), Some("/nextest/code"), "/cargo/code"),
        (None, Some("/nextest/code"), "/nextest/code"),
        (None, None, env!("CARGO_BIN_EXE_code-belt")),
    ] {
        let path = binary_from(|name| {
            match name {
                "CARGO_BIN_EXE_code-belt" => cargo,
                "NEXTEST_BIN_EXE_code-belt" => nextest,
                _ => panic!("an undeclared executable variable"),
            }
            .map(std::ffi::OsString::from)
        });
        assert_eq!(path, PathBuf::from(expected));
    }
}

fn tsrs_path() -> PathBuf {
    workspace_root().join("node_modules/.bin/tsrs")
}

pub(crate) fn assert_pinned_tsrs() {
    let path = tsrs_path();
    assert!(
        path.is_file(),
        "the pinned tsrs is missing at {}; run `bun install --frozen-lockfile`",
        path.display()
    );
    let output = Command::new(path)
        .arg("--version")
        .output()
        .expect("run the pinned tsrs");
    assert!(
        output.status.success(),
        "the pinned tsrs --version failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let version = String::from_utf8_lossy(&output.stdout);
    assert!(
        version.contains("tsrs 7.1.0"),
        "the pinned tsrs reported {version:?}, expected tsrs 7.1.0"
    );
}

/// The search path of a call: the pinned server and the compiler that built this test first.
pub(crate) fn path_with_tsrs() -> std::ffi::OsString {
    let mut paths = vec![
        tsrs_path()
            .parent()
            .expect("the folder of tsrs")
            .to_path_buf(),
        Path::new(env!("CARGO"))
            .parent()
            .expect("the folder of the pinned Rust toolchain")
            .to_path_buf(),
    ];
    paths.extend(std::env::split_paths(
        &std::env::var_os("PATH").unwrap_or_default(),
    ));
    std::env::join_paths(paths).expect("a search path")
}

/// The command that starts the executable with a language server of its own, unless a test names
/// another lifetime, so that no test leaves a keeper behind, and with the cache of the user held in a folder of the
/// build. A test that analyses a temporary workspace must not leave its build folder in the real
/// cache. The folder is shared by the tests of a run; each workspace keeps a folder of its own.
///
/// `RUSTC_WRAPPER` is empty: the cargo of the machine runs rustc through kache, which starts a
/// daemon keyed on the cache folder, and that daemon would outlive the test. The executable and
/// the language server it starts inherit the empty value.
pub(crate) fn command() -> Command {
    let mut command = Command::new(binary());
    command
        .env("XDG_CACHE_HOME", test_cache())
        .env("CODE_BELT_SESSIONS", "call")
        .env("RUSTC_WRAPPER", "");
    command
}

/// The cache that `command` gives the executable.
pub(crate) fn test_cache() -> PathBuf {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("code-cache");
    std::fs::create_dir_all(&folder).expect("the test cache folder");
    folder
}

/// One call of the executable. `--workspace` is added.
pub(crate) fn code(root: &Path, arguments: &[&str]) -> Output {
    command()
        .args(arguments)
        .arg("--workspace")
        .arg(root)
        .env("PATH", path_with_tsrs())
        .output()
        .expect("run code")
}

pub(crate) fn list(value: &Value) -> &[Value] {
    value.as_array().expect("a list")
}

pub(crate) fn text(value: &Value) -> &str {
    value.as_str().expect("a text")
}

/// `file:line:column` of where a span starts.
pub(crate) fn place(span: &Value) -> String {
    format!(
        "{}:{}:{}",
        text(&span["file"]),
        span["start"]["line"],
        span["start"]["column"]
    )
}

/// The places of a keyed list. An alias use is written `file:line:column=alias`.
pub(crate) fn keyed(sites: &Value) -> BTreeSet<String> {
    list(sites)
        .iter()
        .map(|site| text(site).split('=').next().unwrap_or_default().to_owned())
        .collect()
}

/// Where the references of an answer start. A place is in the list once.
pub(crate) fn references(value: &Value) -> BTreeSet<String> {
    let places: Vec<String> = list(&value["references"])
        .iter()
        .map(|reference| place(&reference["span"]))
        .collect();
    let unique: BTreeSet<String> = places.iter().cloned().collect();
    assert_eq!(places.len(), unique.len(), "the answer repeats a reference");
    unique
}

/// The other occurrences of an answer: where each starts, with the kind of its verdict.
pub(crate) fn others(value: &Value) -> BTreeMap<String, String> {
    let places: Vec<(String, String)> = list(&value["others"])
        .iter()
        .map(|other| {
            (
                place(&other["span"]),
                text(&other["verdict"]["kind"]).to_owned(),
            )
        })
        .collect();
    let unique: BTreeMap<String, String> = places.iter().cloned().collect();
    assert_eq!(
        places.len(),
        unique.len(),
        "the answer repeats an occurrence"
    );
    unique
}

pub(crate) fn others_with(value: &Value, verdict: &str) -> BTreeSet<String> {
    others(value)
        .into_iter()
        .filter(|(_, kind)| kind == verdict)
        .map(|(place, _)| place)
        .collect()
}
