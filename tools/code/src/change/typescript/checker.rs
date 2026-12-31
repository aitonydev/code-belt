//! The one place that names the TypeScript compilers of a check. `tsrs` is the compiler of the
//! estate, run in its fast mode. When it is not on the PATH
//! the check runs with the `tsc` of the project, or else the one on the PATH, and says so in a gap,
//! so a fallback is never silent.

use std::path::Path;

use code_contract::ChangeGap;

use crate::change::process::on_path;

/// The compiler that Code Belt prefers, with the flag that selects its fast mode.
const PREFERRED: (&str, &[&str]) = ("tsrs", &["--fast"]);

/// The released compiler, the fallback of a check.
const RELEASED: &str = "tsc";

/// The released compiler that the project installs, or else the one on the PATH.
fn released(root: &Path) -> Option<String> {
    let installed = root.join("node_modules/.bin").join(RELEASED);
    installed
        .is_file()
        .then(|| installed.to_string_lossy().into_owned())
        .or_else(|| on_path(RELEASED).then(|| RELEASED.to_owned()))
}

/// Whether a check of `root` finds a compiler.
pub(in crate::change) fn is_installed(root: &Path) -> bool {
    on_path(PREFERRED.0) || released(root).is_some()
}

/// The words that start every compiler invocation of one check, and the gap that a fallback leaves.
pub(super) struct Compiler {
    pub(super) words: Vec<String>,
    pub(super) fallback: Option<ChangeGap>,
}

impl Compiler {
    /// The compiler that this check runs with.
    pub(super) fn choose(root: &Path) -> Self {
        Self::from_availability(on_path(PREFERRED.0), released(root))
    }

    /// The program itself, which prints the configuration of a project.
    pub(super) fn program(&self) -> &str {
        self.words.first().map_or(RELEASED, String::as_str)
    }

    /// TypeScript 5 accepts explicit roots without reading a nearby project.
    /// TypeScript 6 and tsrs require an explicit choice to ignore that project.
    pub(super) fn standalone(&self, root: &Path, stop: &dyn Fn() -> bool) -> Result<Vec<String>, crate::Ending> {
        let mut command = self.words.clone();
        if self.fallback.is_none() || !self.typescript_five(root, stop)? {
            command.push("--ignoreConfig".to_owned());
        }
        command.extend(super::STANDALONE.iter().map(ToString::to_string));
        Ok(command)
    }

    fn typescript_five(&self, root: &Path, stop: &dyn Fn() -> bool) -> Result<bool, crate::Ending> {
        let version = [self.program().to_owned(), "--version".to_owned()];
        let report = crate::change::process::run_listing(root, &version, &[], stop, &crate::clock::Monotonic)?;
        Ok(crate::session::version_token(&String::from_utf8_lossy(&report.stdout)).is_some_and(|v| v.starts_with("5.")))
    }

    fn from_availability(preferred_found: bool, released: Option<String>) -> Self {
        if preferred_found {
            let words = std::iter::once(PREFERRED.0)
                .chain(PREFERRED.1.iter().copied())
                .map(str::to_owned)
                .collect();
            return Self { words, fallback: None };
        }
        Self {
            words: vec![released.unwrap_or_else(|| RELEASED.to_owned())],
            fallback: Some(ChangeGap::CheckerFallback {
                wanted: PREFERRED.0.to_owned(),
                used: RELEASED.to_owned(),
                reason: format!("{} is not on the PATH", PREFERRED.0),
            }),
        }
    }
}

#[cfg(test)]
#[path = "checker_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "../../../tests/process/internal/typescript_compiler.rs"]
mod process;
