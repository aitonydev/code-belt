//! Cargo project resolution for the Rust provider. A workspace lock is read as recorded. A
//! project without one can resolve offline into the provider's external build folder.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Duration;

use ait_process::{Bounds, End, Input, NativeRunner, Request, Runner};

use crate::session::version_token;

/// The caller's choice of toolchain and of where rustup and Cargo keep theirs. Without it, rustup
/// reads the workspace's toolchain file and refuses a channel that the caller has overridden.
const TOOLCHAIN_CHOICE: [&str; 4] = ["HOME", "RUSTUP_HOME", "CARGO_HOME", "RUSTUP_TOOLCHAIN"];

/// The variable that makes Cargo, from 1.97, read and write the lock at another path.
pub(crate) const LOCK_PATH: &str = "CARGO_RESOLVER_LOCKFILE_PATH";

/// Reads the whole resolution, and fails where Cargo would write the lock.
const LOCKED: &[&str] = &["metadata", "--locked", "--format-version", "1"];

pub(super) struct ExternalLock {
    pub(super) workspace_lock: PathBuf,
    pub(super) path: PathBuf,
    pub(super) sysroot: PathBuf,
}

pub(super) fn check(root: &Path, build_folder: &Path, stop: &dyn Fn() -> bool) -> Result<Option<ExternalLock>, String> {
    let mut environment = toolchain_environment();
    environment.insert("CARGO_TARGET_DIR".into(), build_folder.into());
    let folder = super::cargo_folder(root)?;
    let source_lock = workspace_lock(&folder, stop)?;
    if !source_lock.starts_with(root) {
        return Err("Cargo reported a workspace manifest outside the admitted workspace".to_owned());
    }
    if source_lock
        .try_exists()
        .map_err(|error| error.to_string())?
    {
        command(&folder, Path::new("cargo"), LOCKED, &environment, stop)?;
        return Ok(None);
    }

    let lock = external_lock(&folder, build_folder, source_lock, &environment, stop)?;
    resolved_apart(&folder, lock, environment, stop).map(Some)
}

/// Resolves a nested workspace. Its lock often falls behind, as that of `fuzz` does when the version of
/// the crate it tests moves, so one that Cargo would rewrite is brought up to date in a copy.
pub(super) fn check_nested(
    folder: &Path,
    build_folder: &Path,
    stop: &dyn Fn() -> bool,
) -> Result<Option<ExternalLock>, String> {
    let mut environment = toolchain_environment();
    environment.insert("CARGO_TARGET_DIR".into(), build_folder.into());
    if command(folder, Path::new("cargo"), LOCKED, &environment, stop).is_ok() {
        return Ok(None);
    }
    let own = folder.join("Cargo.lock");
    let lock = external_lock(folder, build_folder, own.clone(), &environment, stop)?;
    if own.is_file() {
        std::fs::copy(&own, &lock.path).map_err(|error| format!("{}: {error}", own.display()))?;
    }
    resolved_apart(folder, lock, environment, stop).map(Some)
}

/// Resolves the workspace of `folder` offline into a lock outside it.
fn resolved_apart(
    folder: &Path,
    lock: ExternalLock,
    mut environment: BTreeMap<OsString, OsString>,
    stop: &dyn Fn() -> bool,
) -> Result<ExternalLock, String> {
    environment.insert(LOCK_PATH.into(), lock.path.clone().into());
    let arguments = ["metadata", "--offline", "--format-version", "1"];
    command(
        folder,
        &lock.sysroot.join("bin/cargo"),
        &arguments,
        &environment,
        stop,
    )?;
    Ok(lock)
}

/// Where Cargo keeps the lock of the workspace that `folder` belongs to, whether or not it exists.
pub(crate) fn workspace_lock(folder: &Path, stop: &dyn Fn() -> bool) -> Result<PathBuf, String> {
    let manifest = command(
        folder,
        Path::new("cargo"),
        &["locate-project", "--workspace", "--message-format", "plain"],
        &toolchain_environment(),
        stop,
    )?;
    let manifest = Path::new(manifest.trim());
    if !manifest.is_absolute() {
        return Err("Cargo reported no absolute path of the workspace manifest".to_owned());
    }
    Ok(manifest.with_file_name("Cargo.lock"))
}

fn toolchain_environment() -> BTreeMap<OsString, OsString> {
    let chosen = TOOLCHAIN_CHOICE
        .iter()
        .filter_map(|name| Some((OsString::from(name), std::env::var_os(name)?)));
    [
        ("PATH".into(), std::env::var_os("PATH").unwrap_or_default()),
        ("RUSTUP_AUTO_INSTALL".into(), "0".into()),
    ]
    .into_iter()
    .chain(chosen)
    .collect()
}

fn external_lock(
    root: &Path,
    build_folder: &Path,
    workspace_lock: PathBuf,
    environment: &BTreeMap<OsString, OsString>,
    stop: &dyn Fn() -> bool,
) -> Result<ExternalLock, String> {
    let sysroot = command(
        root,
        Path::new("rustc"),
        &["--print", "sysroot"],
        environment,
        stop,
    )?;
    let sysroot = PathBuf::from(sysroot.trim());
    if !sysroot.is_absolute() {
        return Err("rustc did not name an absolute toolchain for the missing Cargo.lock".to_owned());
    }
    let version = command(
        root,
        &sysroot.join("bin/cargo"),
        &["--version"],
        environment,
        stop,
    )?;
    let supported = version_token(&version).is_some_and(|version| {
        let mut parts = version.split('.');
        let major = parts.next().and_then(|part| part.parse::<u32>().ok());
        let minor = parts.next().and_then(|part| part.parse::<u32>().ok());
        major.zip(minor).is_some_and(|pair| pair >= (1, 97))
    });
    if !supported {
        return Err("the workspace has no Cargo.lock and an external resolver lock requires Cargo 1.97 or newer".to_owned());
    }
    Ok(ExternalLock { workspace_lock, path: build_folder.join("Cargo.lock"), sysroot })
}

fn command(
    root: &Path,
    program: &Path,
    arguments: &[&str],
    environment: &BTreeMap<OsString, OsString>,
    stop: &dyn Fn() -> bool,
) -> Result<String, String> {
    let request = Request {
        program: program.as_os_str().to_owned(),
        args: arguments.iter().map(OsString::from).collect(),
        cwd: root.to_path_buf(),
        environment: environment.clone(),
        stdin: Input::Closed,
    };
    let bounds = Bounds {
        deadline: Bounds::deadline_after(Duration::from_secs(120)),
        grace: Duration::from_millis(200),
        settlement: Duration::from_secs(2),
        poll_interval: Duration::from_millis(20),
        stdout_limit: 16 * 1024 * 1024,
        stderr_limit: 1024 * 1024,
        stderr_tail: 2048,
    };
    let report = NativeRunner.run(request, bounds, stop);
    match report.end {
        End::Finished(status) if status.success() => {
            String::from_utf8(report.stdout).map_err(|error| format!("{}: {error}", program.display()))
        }
        End::Finished(_) => Err(refusal(&report.stderr)),
        other => Err(format!(
            "{} did not read the workspace: {other:?}",
            program.display()
        )),
    }
}

fn refusal(stderr: &[u8]) -> String {
    let printed = String::from_utf8_lossy(stderr);
    let redacted = ait_core::redact::redact(&printed);
    let line = redacted
        .text()
        .lines()
        .find(|line| line.starts_with("error:"))
        .unwrap_or("Cargo did not resolve the project");
    line.to_owned()
}
