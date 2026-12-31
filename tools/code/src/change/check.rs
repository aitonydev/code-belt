//! The compiler invocations that verify a change: the check of a Rust scope, the projects and
//! standalone sources of a TypeScript scope, the compilation of every Go package with its tests,
//! or the basedpyright check of a Python project.

use std::cell::OnceCell;
use std::collections::BTreeSet;
use std::ffi::OsString;
use std::path::Path;

use ait_core::Missing;
use code_contract::{ChangeGap, WorkspacePath};

use super::Texts;
use super::baseline::Baseline;
use super::compiler_output::Output;
use super::diagnostics;
use super::locks::Locks;
use super::process::{Observed, check_not_run, observe, on_path, shown};
use super::rust_scope;
use super::typescript;
use crate::Ending;
use crate::cache;
use crate::describe::{TSC, missing_program};
use crate::provider::{Language, basedpyright};
use crate::session::NotStarted;

/// The variable that gives the Rust check the build folder of its workspace. Cargo keeps the build
/// state of each build folder apart, so a workspace that shares the caller's target folder cannot
/// make the check of this one look fresh.
const CARGO_BUILD_DIR: &str = "CARGO_BUILD_BUILD_DIR";

/// Compiles every package of the module with its tests, and runs none of them. `-run` alone
/// still runs each package's `TestMain`, which may start services such as a database container, so
/// each test binary is handed to `true` instead of being run.
const GO_CHECK: [&str; 8] = [
    "go", "test", "-count=1", "-run", "^$", "-exec", "true", "./...",
];

const RUST_CHECK: [&str; 6] = [
    "cargo",
    "check",
    "--offline",
    "--quiet",
    "--all-targets",
    "--message-format=json",
];

/// Every compiler invocation required to verify the admitted source scope, and the variables that
/// each of them is given in place of the caller's.
pub(crate) struct Check<'s> {
    pub(super) commands: Vec<Vec<String>>,
    pub(super) environment: Vec<(&'static str, OsString)>,
    pub(crate) gaps: Vec<ChangeGap>,
    pub(super) stop: &'s dyn Fn() -> bool,
    pub(super) baseline: Baseline,
    /// The project checks at the start of commands also identified the files they own.
    pub(super) project_runs: Vec<Observed>,
    /// The commands that failed before the change with no error that can be compared, as a build
    /// script that misses a system library makes them. Such a command says nothing about a change.
    pub(super) failed_before: Vec<Vec<String>>,
    /// The new path of each renamed file, to its old one: the errors of a moved file were there
    /// before under its old name.
    pub(super) renames: std::collections::BTreeMap<WorkspacePath, WorkspacePath>,
    /// How the commands print their diagnostics.
    pub(super) output: Output,
    /// Why the check cannot run at all: its program is not installed.
    pub(super) unchecked: Option<Missing>,
    /// The build folder of the check, held for as long as it may run.
    pub(super) _cache: Option<cache::Folder>,
    /// How each run leaves the lock files of the project as they were.
    pub(super) locks: Locks,
    /// Why a lock file that a run rewrote could not be put back.
    pub(super) unrestored: OnceCell<String>,
}

impl<'s> Check<'s> {
    pub(crate) fn without_compiler(stop: &'s dyn Fn() -> bool) -> Self {
        Self::of(Vec::new(), Vec::new(), stop)
    }

    fn of(commands: Vec<Vec<String>>, environment: Vec<(&'static str, OsString)>, stop: &'s dyn Fn() -> bool) -> Self {
        Self {
            commands,
            environment,
            gaps: Vec::new(),
            stop,
            baseline: Baseline::default(),
            project_runs: Vec::new(),
            failed_before: Vec::new(),
            renames: std::collections::BTreeMap::new(),
            output: Output::Text,
            unchecked: None,
            _cache: None,
            locks: Locks::Unwritten,
            unrestored: OnceCell::new(),
        }
    }

    /// The check of files whose checker is not installed: it never passes, and says which files
    /// were not checked and what installs the checker.
    pub(crate) fn unchecked(missing: Missing, files: &[String], stop: &'s dyn Fn() -> bool) -> Self {
        let were = if files.len() == 1 { "was" } else { "were" };
        let what = format!(
            "{} is not installed, so {} {were} not checked",
            missing.what,
            files.join(", ")
        );
        Self { unchecked: Some(Missing { what, ..missing }), ..Self::without_compiler(stop) }
    }

    pub(crate) fn read(
        root: &Path,
        language: Language,
        edited: &Texts,
        aliases: &std::collections::BTreeMap<WorkspacePath, WorkspacePath>,
        removed: &BTreeSet<WorkspacePath>,
        stop: &'s dyn Fn() -> bool,
    ) -> Result<Self, Ending> {
        let check = match language {
            Language::Rust => {
                let command = rust_check(root)?;
                rust_build_dir(root, &command).map(|folder| {
                    let environment = vec![(CARGO_BUILD_DIR, folder.path.clone().into_os_string())];
                    Self { _cache: Some(folder), ..Self::of(vec![command], environment, stop) }
                })
            }
            Language::TypeScript => typescript::checks(root, edited, aliases, removed, stop),
            Language::Ruby => Ok(Self::of(ruby_checks(edited), Vec::new(), stop)),
            Language::Go | Language::Python | Language::Java => {
                one_command(root, language).map(|(command, environment)| Self::of(vec![command], environment, stop))
            }
        };
        let locks = Locks::of(root, language, || go_flags(root, stop));
        check.map(|check| Self { renames: aliases.clone(), output: Output::of(language), locks, ..check })
    }

    /// The check of a Rust change over the packages that the files of `touched` can break. It
    /// runs the same before and after, so a package that alone gets fewer features fails both
    /// times.
    pub(super) fn covering(mut self, root: &Path, touched: &BTreeSet<WorkspacePath>) -> Result<Self, Ending> {
        if let Some(command) = self.commands.first_mut() {
            command.extend(rust_scope::flags(root, touched, self.stop)?);
        }
        Ok(self)
    }

    /// The check with the errors that it prints before the change. A check that cannot run before
    /// the change counts nothing as existing, and every error after it is then the change's.
    pub(super) fn measured(mut self, root: &Path, renamed: Option<(String, String)>) -> Self {
        let mut projects = std::mem::take(&mut self.project_runs).into_iter();
        let observed: Vec<(&Vec<String>, Observed)> = self
            .commands
            .iter()
            .filter_map(|command| {
                let run = projects.next().or_else(|| {
                    self.observe(root, &before(root, command, &self.renames))
                        .ok()
                })?;
                Some((command, run))
            })
            .collect();
        self.failed_before = observed
            .iter()
            .filter(|(_, run)| !run.succeeded && !comparable(&run.printed))
            .map(|(command, _)| (*command).clone())
            .collect();
        let printed: String = observed.into_iter().map(|(_, run)| run.printed).collect();
        self.baseline = Baseline::of(&printed)
            .moved(&self.renames)
            .renaming(renamed);
        self
    }

    /// Runs every command. It is `None` when all of them pass, and the note of the errors that
    /// were there before when they alone fail. A command that fails with an error that the
    /// baseline does not hold, or with none that can be compared, ends the verification, and so
    /// does one that does not run to its end.
    pub(super) fn verify(&self, root: &Path) -> Result<Option<String>, Unverified> {
        if let Some(missing) = &self.unchecked {
            return Err(Unverified::Unfinished(Ending::Unavailable(missing.clone())));
        }
        let mut existing = Vec::new();
        for command in &self.commands {
            let observed = self
                .observe(root, command)
                .map_err(Unverified::Unfinished)?;
            if !observed.succeeded {
                existing.extend(self.judge(command, &observed.printed)?);
            }
        }
        if let Some(why) = self.unrestored.get() {
            return Err(Unverified::Failed(check_not_run(
                &self.commands.concat(),
                &format!("the check rewrote a lock file that could not be put back: {why}"),
            )));
        }
        Ok((!existing.is_empty()).then(|| {
            format!(
                "it failed before the change and fails no worse: {}",
                existing.join("; ")
            )
        }))
    }

    /// The summary of the errors that a failed run printed when all of them were there before the
    /// change, or the ending that the errors it added make. A run with no error to compare, or with
    /// an error of the configuration, which means that it did not check the files, fails whole,
    /// unless it did so before the change too.
    fn judge(&self, command: &[String], printed: &str) -> Result<Option<String>, Unverified> {
        let added = self.baseline.added(printed);
        match (comparable(printed), added.is_empty()) {
            (true, true) => Ok(diagnostics::summary(printed)),
            (true, false) => Err(Unverified::Failed(check_not_run(
                command,
                &added.join("\n"),
            ))),
            (false, _) if self.failed_before.iter().any(|failed| failed == command) => {
                Err(Unverified::FailedBefore(check_not_run(command, printed)))
            }
            (false, _) => Err(Unverified::Failed(check_not_run(command, printed))),
        }
    }

    fn observe(&self, root: &Path, command: &[String]) -> Result<Observed, Ending> {
        let held = self.locks.hold(root, self.stop).map_err(|error| {
            check_not_run(
                command,
                &format!("a lock file could not be read before it: {error}"),
            )
        })?;
        let environment: Vec<_> = self
            .environment
            .iter()
            .cloned()
            .chain(held.variable())
            .collect();
        let observed = observe(
            root,
            command,
            &environment,
            self.output,
            self.stop,
            &crate::clock::Monotonic,
        );
        if let Err(error) = held.put_back() {
            // The first failure names the file that was left changed.
            self.unrestored.get_or_init(|| error.to_string());
        }
        observed
    }

    pub(super) fn description(&self) -> String {
        if self.commands.is_empty() {
            return "file presence and mode readback".to_owned();
        }
        self.commands
            .iter()
            .map(|command| shown(command))
            .collect::<Vec<_>>()
            .join("; ")
    }
}

/// What the check of `language` needs and this machine does not have.
pub(super) fn missing_checker(root: &Path, language: Language) -> Option<Missing> {
    match language {
        Language::TypeScript => (!typescript::is_installed(root)).then(|| missing_program(TSC)),
        Language::Python => {
            matches!(basedpyright::look(), Err(NotStarted::Missing)).then(|| missing_program(basedpyright::VERSION_PROGRAM))
        }
        other => checker_program(root, other)
            .filter(|program| !on_path(program))
            .map(|program| missing_program(&program)),
    }
}

/// The program that a check of one command starts.
fn checker_program(root: &Path, language: Language) -> Option<String> {
    match language {
        Language::Rust => Some(RUST_CHECK[0].to_owned()),
        Language::Go => Some(GO_CHECK[0].to_owned()),
        Language::Ruby => Some("ruby".to_owned()),
        Language::Java => java_check(root).ok()?.into_iter().next(),
        Language::TypeScript | Language::Python => None,
    }
}

/// Why a check does not verify a change.
pub(super) enum Unverified {
    /// A command did not run to its end, so it says nothing about the change.
    Unfinished(Ending),
    /// A command ran to its end and failed, as it did before the change, with no error that tells
    /// the two runs apart.
    FailedBefore(Ending),
    /// A command ran to its end and failed.
    Failed(Ending),
}

/// Whether a failed run printed errors of files, which can be compared with those of another run.
fn comparable(printed: &str) -> bool {
    !printed.lines().any(diagnostics::is_global) && printed.lines().any(|line| diagnostics::key(line).is_some())
}

/// The command as it reads the tree before the change: a file that moves is named by its old path,
/// and one that the change creates is left out. A compiler that is given a file that is not there
/// checks none of the others, and each error that was there before would then count as added.
fn before(root: &Path, command: &[String], renames: &std::collections::BTreeMap<WorkspacePath, WorkspacePath>) -> Vec<String> {
    let named = |argument: &String| match argument.strip_prefix("./") {
        Some(file) => match renames.iter().find(|(to, _)| to.as_str() == file) {
            Some((_, from)) => Some(format!("./{from}")),
            None => root.join(file).exists().then(|| argument.clone()),
        },
        None => Some(argument.clone()),
    };
    command.iter().filter_map(named).collect()
}

/// The variables a check is given in place of the caller's.
type Environment = Vec<(&'static str, OsString)>;

/// The one command that checks a language whose compiler needs no state of the workspace, and the
/// variables it is given. A module that is not in Go's cache is not fetched: the check reads what
/// is there.
fn one_command(root: &Path, language: Language) -> Result<(Vec<String>, Environment), Ending> {
    match language {
        Language::Go => Ok((
            GO_CHECK.map(str::to_owned).to_vec(),
            vec![("GOPROXY", "off".into())],
        )),
        Language::Python => python_check().map(|command| (command, Vec::new())),
        Language::Java => java_check(root).map(|command| (command, Vec::new())),
        Language::Rust | Language::TypeScript | Language::Ruby => Err(crate::change::refused(
            code_contract::ChangeRefusal::UnsupportedWriter {
                reason: format!(
                    "no compiler check is qualified for a change of {} source",
                    language.profile().name
                ),
            },
        )
        .into()),
    }
}

/// The flags that Go gives each of its commands, from the variable or from its own settings.
fn go_flags(root: &Path, stop: &dyn Fn() -> bool) -> String {
    let asked = ["go", "env", "GOFLAGS"].map(str::to_owned);
    observe(
        root,
        &asked,
        &[],
        Output::Text,
        stop,
        &crate::clock::Monotonic,
    )
    .map_or_else(|_| String::new(), |flags| flags.printed)
}

/// The syntax check of each Ruby file of the change. Ruby has no check of names, so a passing one
/// says only that the files parse: the change of a name, which may miss a use, is refused before.
fn ruby_checks(edited: &Texts) -> Vec<Vec<String>> {
    let sources = edited
        .keys()
        .filter(|file| Language::of(Path::new(file.as_str())) == Some(Language::Ruby));
    sources
        .map(|file| vec!["ruby".to_owned(), "-c".to_owned(), format!("./{file}")])
        .collect()
}

/// The project's own build compiles its sources and tests offline: Maven, through its wrapper when
/// it has one, else Gradle's wrapper. A project with neither has no qualified check. A wrapper is
/// named by its path, since the program runner looks a bare name up on `PATH`.
fn java_check(root: &Path) -> Result<Vec<String>, Ending> {
    let maven = ["-o", "-q", "compile", "test-compile"];
    let gradle = [
        "--offline",
        "--no-daemon",
        "-q",
        "compileJava",
        "compileTestJava",
    ];
    let wrapper = |name: &str| root.join(name).to_string_lossy().into_owned();
    let (program, arguments): (String, &[&str]) = match ["pom.xml", "mvnw", "gradlew"].map(|name| root.join(name).is_file()) {
        [true, true, _] => (wrapper("mvnw"), &maven),
        [true, false, _] => ("mvn".to_owned(), &maven),
        [false, _, true] => (wrapper("gradlew"), &gradle),
        [false, _, false] => {
            return Err(
                crate::change::refused(code_contract::ChangeRefusal::UnsupportedWriter {
                    reason: "a Java project is checked by its Maven or Gradle build, and this one has neither".to_owned(),
                })
                .into(),
            );
        }
    };
    Ok(std::iter::once(program)
        .chain(arguments.iter().map(|argument| (*argument).to_owned()))
        .collect())
}

/// Cargo's check of every target of the workspace, without a download.
fn rust_check(root: &Path) -> Result<Vec<String>, Ending> {
    let mut command = RUST_CHECK.map(str::to_owned).to_vec();
    let folder = crate::provider::cargo_folder(root).map_err(|reason| check_not_run(&command, &reason))?;
    if folder != root {
        command.push("--manifest-path".to_owned());
        command.push(folder.join("Cargo.toml").to_string_lossy().into_owned());
    }
    Ok(command)
}

/// The pinned basedpyright, which reads the project's own configuration from the root, printing
/// only its errors.
fn python_check() -> Result<Vec<String>, Ending> {
    let named = || vec![basedpyright::VERSION_PROGRAM.to_owned()];
    let program = basedpyright::checker().map_err(|not_started| {
        let reason = match not_started {
            NotStarted::Missing => "the pinned basedpyright is not installed".to_owned(),
            NotStarted::Failed(reason) => reason,
        };
        check_not_run(&named(), &reason)
    })?;
    let mut command = Vec::new();
    for part in program {
        command.push(
            part.into_os_string()
                .into_string()
                .map_err(|_| check_not_run(&named(), "its path is not UTF-8"))?,
        );
    }
    command.extend(["--outputjson", "--level", "error"].map(str::to_owned));
    Ok(command)
}

/// The build folder of the Rust check, in the user's cache. A check without one does not run, and
/// never falls back to Cargo's default: that default is the target folder that a sibling workspace
/// may share, which is the race the folder exists to prevent.
fn rust_build_dir(root: &Path, command: &[String]) -> Result<cache::Folder, Ending> {
    match cache::prepare_check_folder(root) {
        Ok(Some(folder)) => Ok(folder),
        Ok(None) => Err(check_not_run(
            command,
            "set XDG_CACHE_HOME or HOME: the check needs a folder for its build",
        )),
        Err(error) => Err(check_not_run(
            command,
            &format!("the build folder of the check could not be prepared: {error}"),
        )),
    }
}

#[cfg(test)]
#[path = "../../tests/process/internal/change_checks.rs"]
mod process;
