//! Native control-group ownership for a command that must outlive its submitting caller.

use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::io;
use std::num::NonZeroU64;
use std::path::PathBuf;
use std::process::Child;

use crate::ChildCommand;

/// A caller-recorded, noninteractive command in a native user scope with a memory ceiling.
/// The native manager retains the scope after the submitting caller exits.
pub struct UserScope {
    command: std::process::Command,
    unit: String,
    slice: String,
    memory_max_bytes: NonZeroU64,
}

impl std::fmt::Debug for UserScope {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("UserScope")
            .field("unit", &self.unit)
            .field("slice", &self.slice)
            .field("memory_max_bytes", &self.memory_max_bytes)
            .finish_non_exhaustive()
    }
}

impl UserScope {
    /// Prepares the admitted command without starting a process. Record `unit` before launch.
    /// Launch requires `slice` to exist in the native user manager.
    ///
    /// # Errors
    ///
    /// An invalid scope or slice name, or an unavailable native backend.
    pub fn new(command: ChildCommand, unit: &str, slice: &str, memory_max_bytes: NonZeroU64) -> io::Result<Self> {
        native_command(command, unit, slice, memory_max_bytes).map(|command| Self {
            command,
            unit: unit.to_owned(),
            slice: slice.to_owned(),
            memory_max_bytes,
        })
    }

    /// Whether the process is in this named scope and slice, with no higher memory ceiling.
    ///
    /// # Errors
    ///
    /// The native membership or memory limit cannot be observed, or the backend is unqualified.
    #[cfg(target_os = "linux")]
    pub fn contains_process(&self, pid: u32) -> io::Result<bool> {
        let membership = std::fs::read_to_string(format!("/proc/{pid}/cgroup"))?;
        let group = membership
            .lines()
            .find_map(|line| line.strip_prefix("0::"))
            .ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::Unsupported,
                    "unified control groups are required",
                )
            })?;
        let path = std::path::Path::new(group);
        if path.file_name() != Some(OsStr::new(&self.unit))
            || path.parent().and_then(std::path::Path::file_name) != Some(OsStr::new(&self.slice))
        {
            return Ok(false);
        }
        let limit = std::fs::read_to_string(format!("/sys/fs/cgroup{group}/memory.max"))?;
        Ok(limit
            .trim()
            .parse::<u64>()
            .is_ok_and(|limit| limit > 0 && limit <= self.memory_max_bytes.get()))
    }

    /// This platform has no qualified native scope observer.
    ///
    /// # Errors
    ///
    /// Always returns `Unsupported`.
    #[cfg(not(target_os = "linux"))]
    pub fn contains_process(&self, _pid: u32) -> io::Result<bool> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "owned_user_unit_unavailable: no qualified native user-unit backend",
        ))
    }

    /// Starts the launcher. Its owner must reap it and observe command readiness separately.
    ///
    /// # Errors
    ///
    /// The slice could not be verified or the launcher could not be spawned.
    /// Successful spawn is not application readiness.
    pub fn spawn(mut self) -> io::Result<Child> {
        self.check_slice()?;
        self.command.spawn()
    }

    /// Replaces this process with the native scope launcher. Only returns when replacement fails.
    pub fn enter(mut self) -> io::Error {
        use std::os::unix::process::CommandExt;
        if let Err(error) = self.check_slice() {
            return error;
        }
        self.command.exec()
    }

    #[cfg(target_os = "linux")]
    fn check_slice(&self) -> io::Result<()> {
        use crate::{Bounds, End, Input, NativeRunner, Request, Runner};
        use std::time::Duration;

        let request = Request {
            program: "/usr/bin/systemctl".into(),
            args: [
                "--user",
                "show",
                "--property=LoadState",
                "--property=FragmentPath",
                "--property=DropInPaths",
                "--property=Transient",
                self.slice.as_str(),
            ]
            .into_iter()
            .map(Into::into)
            .collect(),
            cwd: self
                .command
                .get_current_dir()
                .unwrap_or_else(|| std::path::Path::new("/"))
                .to_owned(),
            environment: self
                .command
                .get_envs()
                .filter_map(|(key, value)| Some((key.to_os_string(), value?.to_os_string())))
                .collect(),
            stdin: Input::Closed,
        };
        let bounds = Bounds {
            deadline: Bounds::deadline_after(Duration::from_secs(2)),
            grace: Duration::from_millis(50),
            settlement: Duration::from_millis(200),
            poll_interval: Duration::from_millis(10),
            stdout_limit: 8192,
            stderr_limit: 1024,
            stderr_tail: 0,
        };
        let report = NativeRunner.run(request, bounds, &|| false);
        if matches!(report.end, End::Finished(status) if status.success()) && configured_slice(&report.stdout) {
            return Ok(());
        }
        Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!(
                "owned_user_slice_unavailable: the native manager could not verify slice {}",
                self.slice
            ),
        ))
    }

    #[cfg(not(target_os = "linux"))]
    fn check_slice(&self) -> io::Result<()> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            format!(
                "owned_user_unit_unavailable: no qualified native user-unit backend for slice {}",
                self.slice
            ),
        ))
    }
}

#[cfg(target_os = "linux")]
fn native_command(
    command: ChildCommand,
    unit: &str,
    slice: &str,
    memory_max_bytes: NonZeroU64,
) -> io::Result<std::process::Command> {
    use std::os::unix::process::CommandExt;
    use std::process::Command;

    native_name(unit, "scope")?;
    native_name(slice, "slice")?;
    let mut native = Command::new("/usr/bin/systemd-run");
    native
        .args([
            "--user",
            "--expand-environment=no",
            "--scope",
            "--collect",
            "--quiet",
            "--no-ask-password",
        ])
        .arg(format!("--unit={unit}"))
        .arg(format!("--slice={slice}"))
        .arg(format!("--property=MemoryMax={memory_max_bytes}"))
        .arg("--property=MemorySwapMax=0")
        // A process that outgrows the limit ends alone, not with every other one of the unit.
        .arg("--property=OOMPolicy=continue")
        .arg("--")
        .arg(command.program)
        .args(command.args)
        .process_group(0);
    unattended(&mut native, command.cwd, command.environment);
    Ok(native)
}

/// Starts `command` with closed streams, for a caller whose machine
/// has no native manager. Nothing but the process itself then bounds what it uses, and its owner
/// must reap it while the owner lives.
///
/// # Errors
///
/// The program could not be started.
pub fn spawn_detached(command: ChildCommand) -> io::Result<Child> {
    let mut detached = std::process::Command::new(command.program);
    detached.args(command.args);
    unattended(&mut detached, command.cwd, command.environment);
    detached.spawn()
}

/// Gives `command` exactly this folder and environment, and closed streams.
fn unattended(command: &mut std::process::Command, cwd: PathBuf, environment: BTreeMap<OsString, OsString>) {
    use std::process::Stdio;

    command
        .current_dir(cwd)
        .env_clear()
        .envs(environment)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
}

/// The runtime folder through which this user's native manager is reached. A caller may point
/// `XDG_RUNTIME_DIR` at a folder of its own; the manager is reached only through this one.
#[must_use]
pub fn user_manager_runtime_dir() -> PathBuf {
    PathBuf::from(format!("/run/user/{}", rustix::process::getuid().as_raw()))
}

/// The program and arguments of `systemd-run --user <options> -- program args` for a caller whose
/// `XDG_RUNTIME_DIR` is `caller_runtime`. The launcher always reaches the manager through
/// [`user_manager_runtime_dir`], the program keeps the caller's value, or has none when the
/// caller had none, and its arguments arrive unexpanded.
#[must_use]
pub fn user_manager_argv(
    options: &[OsString],
    caller_runtime: Option<&OsStr>,
    program: OsString,
    args: Vec<OsString>,
) -> (OsString, Vec<OsString>) {
    const LAUNCHER: &str = "/usr/bin/systemd-run";
    let manager = user_manager_runtime_dir();
    let launch = ["--user".into(), "--expand-environment=no".into()]
        .into_iter()
        .chain(options.iter().cloned())
        .chain(std::iter::once("--".into()));
    if caller_runtime == Some(manager.as_os_str()) {
        let launched = launch.chain(std::iter::once(program)).chain(args);
        return (LAUNCHER.into(), launched.collect());
    }
    let setting = |value: &OsStr| {
        let mut setting = OsString::from("XDG_RUNTIME_DIR=");
        setting.push(value);
        setting
    };
    let restore = caller_runtime.map_or_else(
        || vec!["-u".into(), "XDG_RUNTIME_DIR".into()],
        |value| vec![setting(value)],
    );
    let launched = [setting(manager.as_os_str()), LAUNCHER.into()]
        .into_iter()
        .chain(launch)
        .chain(std::iter::once("/usr/bin/env".into()))
        .chain(restore)
        .chain(std::iter::once(program))
        .chain(args);
    ("/usr/bin/env".into(), launched.collect())
}

/// The native owned-scope backend is not yet qualified on this platform.
///
/// # Errors
///
/// Always returns `Unsupported`; no process starts.
#[cfg(not(target_os = "linux"))]
fn native_command(
    _command: ChildCommand,
    _unit: &str,
    _slice: &str,
    _memory_max_bytes: NonZeroU64,
) -> io::Result<std::process::Command> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "owned_user_unit_unavailable: no qualified native user-unit backend",
    ))
}

#[cfg(target_os = "linux")]
fn native_name(name: &str, extension: &str) -> io::Result<()> {
    let path = std::path::Path::new(name);
    if name.len() > 128
        || path.extension() != Some(OsStr::new(extension))
        || path
            .file_stem()
            .is_none_or(|stem| stem.is_empty() || stem == "-")
        || !name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"-_.".contains(&byte))
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("invalid owned {extension} name"),
        ));
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn configured_slice(bytes: &[u8]) -> bool {
    let Ok(text) = std::str::from_utf8(bytes) else {
        return false;
    };
    let properties: BTreeMap<_, _> = text
        .lines()
        .filter_map(|line| line.split_once('='))
        .collect();
    properties.get("LoadState") == Some(&"loaded")
        && (properties.get("Transient") == Some(&"yes")
            || ["FragmentPath", "DropInPaths"]
                .iter()
                .any(|field| properties.get(field).is_some_and(|value| !value.is_empty())))
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::configured_slice;

    #[test]
    fn a_configured_loaded_slice_is_distinct_from_an_implicit_slice() {
        for (properties, expected) in [
            (
                "LoadState=loaded\nFragmentPath=/units/app-heavy.slice\nTransient=no\n",
                true,
            ),
            ("Transient=yes\nLoadState=loaded\nFragmentPath=\n", true),
            (
                "LoadState=loaded\nDropInPaths=/units/app-heavy.slice.d/memory.conf\n",
                true,
            ),
            (
                "LoadState=loaded\nFragmentPath=\nDropInPaths=\nTransient=no\n",
                false,
            ),
            (
                "LoadState=not-found\nFragmentPath=/units/missing.slice\n",
                false,
            ),
        ] {
            assert_eq!(
                configured_slice(properties.as_bytes()),
                expected,
                "{properties}"
            );
        }
    }
}
