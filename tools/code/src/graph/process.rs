//! One bounded run of a program for the module graph and for reach. The child receives the
//! environment that its caller chose, the folder it is given and no standard input, unless its
//! caller gives it one. A run ends at its deadline or when the question is stopped, and its output is limited.

use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::path::Path;
use std::time::Duration;

use ait_process::{Bounds, End, Input, NativeRunner, Request, Runner, Stop};

use crate::session::{FailureKind, NoAnswer};

/// The most that a program may print.
const OUTPUT_LIMIT: usize = 16 * 1024 * 1024;

/// What a run printed, and whether it exited with success. A program may exit with a failure code
/// and still print its answer, as Fallow does when it finds issues.
#[derive(Clone)]
pub(crate) struct Exit {
    pub(crate) success: bool,
    pub(crate) stdout: Vec<u8>,
    pub(crate) stderr: Vec<u8>,
}

/// The standard output of a run that finished with success, or why it gave none.
pub(crate) fn run(
    program: impl AsRef<OsStr>,
    args: Vec<OsString>,
    cwd: &Path,
    environment: BTreeMap<OsString, OsString>,
    stop: &dyn Fn() -> bool,
) -> Result<Vec<u8>, NoAnswer> {
    printed(exit(program, args, cwd, environment, stop)?)
}

/// The standard output of a program that reads `stdin` and prints at most `limit` bytes.
pub(crate) fn feed(
    program: impl AsRef<OsStr>,
    args: Vec<OsString>,
    cwd: &Path,
    environment: BTreeMap<OsString, OsString>,
    (stdin, limit): (Vec<u8>, usize),
    stop: &dyn Fn() -> bool,
) -> Result<Vec<u8>, NoAnswer> {
    let request =
        Request { program: program.as_ref().to_owned(), args, cwd: cwd.to_path_buf(), environment, stdin: Input::Bytes(stdin) };
    printed(settled(request, limit, stop)?)
}

fn printed(exit: Exit) -> Result<Vec<u8>, NoAnswer> {
    if exit.success {
        Ok(exit.stdout)
    } else {
        Err(NoAnswer::Failed(
            FailureKind::Permanent,
            String::from_utf8_lossy(&exit.stderr).into_owned(),
        ))
    }
}

/// What the run printed and how it exited. A run that ended without an exit (a deadline, a signal
/// or a stop) gives no answer.
pub(crate) fn exit(
    program: impl AsRef<OsStr>,
    args: Vec<OsString>,
    cwd: &Path,
    environment: BTreeMap<OsString, OsString>,
    stop: &dyn Fn() -> bool,
) -> Result<Exit, NoAnswer> {
    let request =
        Request { program: program.as_ref().to_owned(), args, cwd: cwd.to_path_buf(), environment, stdin: Input::Closed };
    settled(request, OUTPUT_LIMIT, stop)
}

fn settled(request: Request, stdout_limit: usize, stop: &dyn Fn() -> bool) -> Result<Exit, NoAnswer> {
    let bounds = Bounds {
        deadline: Bounds::deadline_after(Duration::from_secs(60)),
        grace: Duration::from_millis(200),
        settlement: Duration::from_secs(2),
        poll_interval: Duration::from_millis(20),
        stdout_limit,
        stderr_limit: 1024 * 1024,
        stderr_tail: 4096,
    };
    let report = NativeRunner.run(request, bounds, stop);
    match report.end {
        End::Finished(status) => Ok(Exit { success: status.success(), stdout: report.stdout, stderr: report.stderr }),
        End::Stopped { reason: Stop::Cancelled, .. } => Err(NoAnswer::Stopped),
        end => Err(NoAnswer::Failed(FailureKind::Permanent, format!("{end:?}"))),
    }
}
