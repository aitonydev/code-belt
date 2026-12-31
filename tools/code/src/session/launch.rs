//! Which program runs, and how it starts: `tsrs` is found on `PATH` and nowhere else, the native
//! binary beside the `tsrs` script is preferred, and the folders of the search path are made
//! absolute against the caller. A version manager's shim or proxy on the search path stands for
//! the copy that the manager names, and that copy is what runs. This is the one place of the
//! session code that constructs a process: the language server and the keeper are both started
//! here.

mod keeper;
mod memory;
mod probe;
mod temporary;
pub(super) use keeper::{KeeperBound, enter_keeper_scope, keeper, keeper_isolated};
pub(super) use memory::output_of;
pub(super) use temporary::Temporary;

use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::time::Duration;

pub(crate) use probe::{installed, look, version_token};

use super::NotStarted;
use ait_process::{Bounds, ChildCommand, End, Input, NativeRunner, Request, Runner};

/// The bound of one question that a version manager answers about its copy of a program.
const QUESTION_BOUND: Duration = Duration::from_secs(5);

const NODE_ENV: [&str; 5] = [
    "NODE_OPTIONS",
    "NODE_PATH",
    "NODE_COMPILE_CACHE",
    "TSS_LOG",
    "TSS_TRACE",
];

/// The variables that a server reads to answer what Code Belt asks of it. In a project that installs
/// sorbet-static, ruby-lsp leaves the definitions of calls on `self` and of the workspace's
/// constants, its references and its renames to the Sorbet server, which Code Belt does not run; this
/// variable makes it answer them itself (`GlobalState#detect_typechecker` of ruby-lsp 0.26).
const SETTINGS: [(&str, &[(&str, &str)]); 1] = [("ruby-lsp", &[("RUBY_LSP_BYPASS_TYPECHECKER", "1")])];

/// The variables that `program` is started with, beside those of this process.
fn settings_of(program: &str) -> &'static [(&'static str, &'static str)] {
    SETTINGS
        .iter()
        .find(|(name, _)| *name == program)
        .map_or(&[], |(_, settings)| settings)
}

fn owned(arguments: &[&str]) -> Vec<OsString> {
    arguments.iter().map(OsString::from).collect()
}

pub(super) struct Launch {
    /// The arguments that start the server on its standard streams.
    arguments: Vec<OsString>,
    on_the_path: PathBuf,
    search_path: OsString,
    binary: Option<PathBuf>,
    script: Option<PathBuf>,
    pub(super) cargo_build_folder: Option<PathBuf>,
    settings: &'static [(&'static str, &'static str)],
}

impl Launch {
    pub(super) fn resolve(workspace: &Path, program: &str, arguments: &[&str]) -> Result<Self, NotStarted> {
        // The server runs in the workspace, and a relative name means another file there. So the
        // names that the caller gave are joined to the caller's folder before the server starts.
        let current = std::env::current_dir().ok();
        let folders = std::env::var_os("PATH").map_or_default(|search_path| search_folders(&search_path, current.as_deref()));
        let on_the_path = folders
            .iter()
            .map(|folder| folder.join(program))
            .filter(|candidate| candidate.is_file())
            .find_map(|candidate| admitted(candidate, program, workspace))
            .ok_or(NotStarted::Missing)?;
        let search_path = std::env::join_paths(&folders).map_err(|error| NotStarted::Failed(format!("PATH: {error}")))?;
        // An empty variable is no choice: the script reads it as unset. Only the tsrs script
        // reads the variable.
        let binary = std::env::var_os("TSRS_BINARY")
            .filter(|binary| program == "tsrs" && !binary.is_empty())
            .map(|binary| {
                in_the_callers_folder(Path::new(&binary), current.as_deref()).ok_or_else(|| {
                    NotStarted::Failed("TSRS_BINARY is a relative path, and the current folder cannot be read".to_owned())
                })
            })
            .transpose()?;

        Ok(Self {
            arguments: owned(arguments),
            on_the_path,
            search_path,
            binary,
            script: None,
            cargo_build_folder: None,
            settings: settings_of(program),
        })
    }

    /// A launch of the program at `program`, with the search path of this process. A test starts
    /// its own fake server this way, without a search path of its own.
    #[cfg(test)]
    pub(super) fn at(program: PathBuf, arguments: &'static [&'static str]) -> Self {
        Self {
            arguments: owned(arguments),
            on_the_path: program,
            search_path: std::env::var_os("PATH").unwrap_or_default(),
            binary: None,
            script: None,
            cargo_build_folder: None,
            settings: &[],
        }
    }

    pub(super) fn bundle(program: &Path, script: PathBuf, arguments: &[&str]) -> Self {
        Self {
            arguments: owned(arguments),
            on_the_path: program.to_owned(),
            search_path: std::env::var_os("PATH").unwrap_or_default(),
            binary: None,
            script: Some(script),
            cargo_build_folder: None,
            settings: &[],
        }
    }

    /// The ordered implementations admitted for this launch, with the native binary first.
    pub(super) fn commands(&self, folder: &Path) -> Vec<ChildCommand> {
        let native = if self.binary.is_none() && self.script.is_none() {
            native_beside(&self.on_the_path)
        } else {
            None
        };
        native
            .into_iter()
            .chain(std::iter::once(self.on_the_path.clone()))
            .map(|program| self.child_command(&program, folder))
            .collect()
    }

    fn words(&self) -> impl Iterator<Item = &OsStr> {
        self.script
            .as_ref()
            .into_iter()
            .flat_map(|script| [OsStr::new("--no-global-search-paths"), script.as_os_str()])
            .chain(self.arguments.iter().map(OsString::as_os_str))
    }

    fn child_command(&self, program: &Path, folder: &Path) -> ChildCommand {
        let mut environment: BTreeMap<OsString, OsString> = std::env::vars_os().collect();
        environment.insert(OsString::from("PATH"), self.search_path.clone());
        if let Some(folder) = &self.cargo_build_folder {
            // The native expandMacro request otherwise starts rustfmt for every
            // site. We parse the unformatted expansion and never request edits
            // from this formatter. Respect an explicit toolchain choice.
            environment.entry(OsString::from("RUSTFMT")).or_default();
            // rust-analyzer also runs Cargo for workspace and target discovery, outside its build command.
            environment.extend(
                ["CARGO_TARGET_DIR", "CARGO_BUILD_BUILD_DIR"].map(|name| (OsString::from(name), folder.as_os_str().to_owned())),
            );
        }
        environment.extend(
            self.settings
                .iter()
                .map(|(name, value)| (OsString::from(name), OsString::from(value))),
        );
        if let Some(binary) = &self.binary {
            environment.insert(OsString::from("TSRS_BINARY"), binary.as_os_str().to_owned());
        }
        if self.script.is_some() {
            for variable in NODE_ENV {
                environment.remove(OsStr::new(variable));
            }
        }
        ChildCommand {
            program: program.as_os_str().to_owned(),
            args: self.words().map(OsStr::to_owned).collect(),
            cwd: folder.to_path_buf(),
            environment,
        }
    }
}

/// `path` as the caller means it: joined to the caller's folder when it is relative. `None`: it
/// is relative and that folder cannot be read, so it names nothing.
fn in_the_callers_folder(path: &Path, current: Option<&Path>) -> Option<PathBuf> {
    if path.is_absolute() {
        Some(path.to_path_buf())
    } else {
        current.map(|current| current.join(path))
    }
}

/// The folders of a search path, each absolute. The empty folder means the caller's own.
fn search_folders(search_path: &OsStr, current: Option<&Path>) -> Vec<PathBuf> {
    std::env::split_paths(search_path)
        .filter_map(|folder| in_the_callers_folder(&folder, current))
        .collect()
}

/// A version manager whose shim or proxy stands in front of a server on the search path.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Manager {
    Rustup,
    Mise,
}

impl Manager {
    /// The manager that the file `target` is, by the name it resolves to.
    fn of(target: &Path) -> Option<Self> {
        match target.file_name()?.to_str()? {
            "rustup" => Some(Self::Rustup),
            "mise" => Some(Self::Mise),
            _ => None,
        }
    }

    /// The words that make the manager name its copy of `program`.
    const fn question(self, program: &str) -> [&str; 2] {
        match self {
            Self::Rustup => ["which", program],
            Self::Mise => ["where", program],
        }
    }
}

/// The program that a search-path candidate runs. A rustup proxy whose toolchain lacks the
/// program falls back along the search path, and two such proxies can pass the request back and
/// forth; a mise shim runs its tool only as its own search finds it. So a manager's copy is run
/// instead. A rustup proxy with no copy is no server here, and the search goes on.
fn admitted(candidate: PathBuf, program: &str, workspace: &Path) -> Option<PathBuf> {
    let Ok(target) = std::fs::canonicalize(&candidate) else {
        return Some(candidate);
    };
    match Manager::of(&target) {
        None => Some(candidate),
        Some(Manager::Rustup) => copy_named_by(Manager::Rustup, &target, program, workspace),
        Some(Manager::Mise) => Some(copy_named_by(Manager::Mise, &target, program, workspace).unwrap_or(candidate)),
    }
}

/// The file that the command name `program` runs in `folder`, past a mise shim: the shim of mise
/// takes several times as long to start as `cargo` or `go` takes to answer. The name itself where
/// no shim stands in front of it, or where mise names no file for it.
pub(crate) fn behind_the_shim(program: &str, folder: &Path) -> PathBuf {
    let named = || {
        let first = search_folders(
            &std::env::var_os("PATH")?,
            std::env::current_dir().ok().as_deref(),
        )
        .into_iter()
        .map(|at| at.join(program))
        .find(|candidate| candidate.is_file())?;
        let shim = std::fs::canonicalize(first).ok()?;
        (Manager::of(&shim) == Some(Manager::Mise)).then_some(())?;
        manager_answer(&shim, ["which", program], folder).filter(|answer| answer.is_file())
    };
    named().unwrap_or_else(|| PathBuf::from(program))
}

/// The copy of `program` that `manager` names, when that copy is a file. The manager runs as the
/// binary it is, so that it dispatches on its own name, in the workspace and under a deadline.
fn copy_named_by(manager: Manager, binary: &Path, program: &str, workspace: &Path) -> Option<PathBuf> {
    let answer = manager_answer(binary, manager.question(program), workspace)?;
    let copy = match manager {
        Manager::Rustup => answer,
        Manager::Mise => answer.join(program),
    };
    copy.is_file().then_some(copy)
}

/// The absolute path that a manager prints for a question, when the manager succeeds.
fn manager_answer(binary: &Path, words: [&str; 2], workspace: &Path) -> Option<PathBuf> {
    let request = Request {
        program: binary.as_os_str().to_owned(),
        args: words.into_iter().map(OsString::from).collect(),
        cwd: workspace.to_path_buf(),
        environment: std::env::vars_os().collect::<BTreeMap<_, _>>(),
        stdin: Input::Closed,
    };
    let bounds = Bounds {
        deadline: Bounds::deadline_after(QUESTION_BOUND),
        grace: Duration::from_millis(50),
        settlement: Duration::from_secs(1),
        poll_interval: Duration::from_millis(10),
        stdout_limit: 4096,
        stderr_limit: 1024,
        stderr_tail: 0,
    };
    let report = NativeRunner.run(request, bounds, &|| false);
    if !matches!(report.end, End::Finished(status) if status.success()) {
        return None;
    }
    let text = String::from_utf8(report.stdout).ok()?;
    let path = PathBuf::from(text.trim_end_matches(['\n', '\r']));
    path.is_absolute().then_some(path)
}

/// The native program that the `tsrs` script at `launcher` would start: the one program
/// `node_modules/@tsrs/<platform>/tsrs` beside the package of the script. `None`: the path is
/// no such script, or the number of installed platforms is not one, and then the script chooses.
pub(crate) fn native_beside(launcher: &Path) -> Option<PathBuf> {
    // `node_modules/.bin/tsrs` is a link to `node_modules/tsrs/bin/tsrs`.
    let script = std::fs::canonicalize(launcher).ok()?;
    let package = script.parent()?.parent()?;
    if package.file_name()? != "tsrs" || !package.join("package.json").is_file() {
        return None;
    }
    let mut natives = std::fs::read_dir(package.parent()?.join("@tsrs"))
        .ok()?
        .filter_map(Result::ok)
        .map(|platform| platform.path().join("tsrs"))
        .filter(|program| program.is_file());
    match (natives.next(), natives.next()) {
        (Some(native), None) => Some(native),
        _ => None,
    }
}

#[cfg(test)]
#[path = "launch_tests.rs"]
mod tests;
