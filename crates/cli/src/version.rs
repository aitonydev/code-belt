//! Build identity: package version, source commit and uncommitted changes.
//! [`stamp`] sets `AIT_BUILD_COMMIT`, `AIT_BUILD_DIRTY` and the shared `AIT_BUILD_LINE`;
//! without Git, the line names the unknown source identity.
use std::process::Command;

/// What an executable was built from.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Build {
    version: &'static str,
    commit: Option<&'static str>,
    dirty: Option<&'static str>,
}

impl Build {
    /// The build of the crate that calls it. An executable passes
    /// `env!("CARGO_PKG_VERSION")`, `option_env!("AIT_BUILD_COMMIT")` and
    /// `option_env!("AIT_BUILD_DIRTY")`, which its build script sets.
    #[must_use]
    pub const fn new(version: &'static str, commit: Option<&'static str>, dirty: Option<&'static str>) -> Self {
        Self { version, commit, dirty }
    }

    /// The version line after the name of the tool: `0.0.0 (commit 886b585…, clean)`.
    #[must_use]
    pub fn line(&self) -> String {
        line(self.version, self.commit, self.dirty)
    }
}

fn line(version: &str, commit: Option<&str>, dirty: Option<&str>) -> String {
    let tree = match dirty {
        Some("true") => "with changes that no commit holds",
        Some("false") => "clean",
        _ => "the state of its tree unknown",
    };
    commit.filter(|commit| !commit.is_empty()).map_or_else(
        || format!("{version} (built without git: no commit is known)"),
        |commit| format!("{version} (commit {commit}, {tree})"),
    )
}

/// The [`Build`] of the executable whose source calls it, from its version and the variables
/// that its build script, [`stamp`], sets.
#[macro_export]
macro_rules! build {
    () => {
        $crate::Build::new(
            env!("CARGO_PKG_VERSION"),
            option_env!("AIT_BUILD_COMMIT"),
            option_env!("AIT_BUILD_DIRTY"),
        )
    };
}

fn git(arguments: &[&str]) -> Option<String> {
    let output = Command::new("git")
        .arg("--no-optional-locks")
        .args(arguments)
        .output()
        .ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

/// The build script of an executable: `fn main() { ait_cli::stamp(); }`.
///
/// It tells cargo the commit that is built and whether the tree holds changes that no commit
/// holds, for [`Build`], plus `AIT_BUILD_LINE` for libraries recording the same identity without
/// a runtime CLI dependency. With no Git, the line explicitly names the unknown source.
/// Git runs without optional locks, so a build inside a hook never takes the lock of the
/// index that a commit holds. The script runs again when the commit moves, the index changes or
/// a file of the executable's own `src` changes; a change to another crate that is not staged
/// is seen at the next of those.
#[expect(
    clippy::print_stdout,
    reason = "a build script speaks to cargo on standard output"
)]
pub fn stamp() {
    println!("cargo::rerun-if-changed=src");
    let reference = git(&["symbolic-ref", "-q", "HEAD"]);
    for name in ["HEAD", "index"].into_iter().chain(reference.as_deref()) {
        if let Some(file) = git(&["rev-parse", "--git-path", name]) {
            println!("cargo::rerun-if-changed={file}");
        }
    }
    let commit = git(&["rev-parse", "HEAD"]);
    let dirty = git(&["status", "--porcelain", "--untracked-files=no"]).map(|changes| (!changes.is_empty()).to_string());
    for (key, value) in [
        ("AIT_BUILD_COMMIT", commit.as_deref()),
        ("AIT_BUILD_DIRTY", dirty.as_deref()),
    ] {
        if let Some(value) = value {
            println!("cargo::rustc-env={key}={value}");
        }
    }
    let version = std::env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "unknown package version".to_owned());
    println!(
        "cargo::rustc-env=AIT_BUILD_LINE={}",
        line(&version, commit.as_deref(), dirty.as_deref())
    );
}
