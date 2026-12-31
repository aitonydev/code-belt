//! Compiler process admission, bounded supervision and redacted diagnostics.
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Duration;

use ait_process::{Bounds, Cleanup, End, Input, NativeRunner, Request, Runner, Stop};
use code_contract::ChangeRefusal;

use crate::Ending;
use crate::clock::Clock;

/// A failed compilation may still list every file. Only a real exit of
/// the compiler supplies evidence. Keep diagnostics and status together.
pub(super) fn run_listing(
    root: &Path,
    check: &[String],
    overrides: &[(&str, OsString)],
    stop: &dyn Fn() -> bool,
    clock: &dyn Clock,
) -> Result<ait_process::Report, Ending> {
    let report = bounded(request(root, check, overrides)?, LIMIT, stop, clock);
    if matches!(&report.end, End::Finished(status) if status.code().is_some()) {
        return Ok(report);
    }
    Err(unanswered(check, stop, &report))
}

/// Runs a program that reads `input` and answers on its standard output, within the bound of a
/// compiler.
pub(super) fn filter(
    root: &Path,
    check: &[String],
    input: Vec<u8>,
    stop: &dyn Fn() -> bool,
    clock: &dyn Clock,
) -> Result<Vec<u8>, Ending> {
    let request = Request { stdin: Input::Bytes(input), ..request(root, check, &[])? };
    let report = bounded(request, LIMIT, stop, clock);
    if matches!(&report.end, End::Finished(status) if status.success()) {
        return Ok(report.stdout);
    }
    Err(unanswered(check, stop, &report))
}

/// Runs a program for what it writes to files, within `limit`; it answers only when it succeeds.
/// Its process group ends with it, past the limit and on a cancellation too.
pub(super) fn within(
    limit: Duration,
    root: &Path,
    check: &[String],
    stop: &dyn Fn() -> bool,
    clock: &dyn Clock,
) -> Result<(), Ending> {
    let report = bounded(request(root, check, &[])?, limit, stop, clock);
    if matches!(&report.end, End::Finished(status) if status.success()) {
        return Ok(());
    }
    Err(unanswered(check, stop, &report))
}

/// What a compiler printed, standard output first, and whether it succeeded.
pub(super) struct Observed {
    pub(super) succeeded: bool,
    pub(super) printed: String,
}

/// Runs a compiler invocation and reports what it printed whatever its exit status says. Only a
/// compiler that did not end with a status, or was stopped, is no answer.
pub(super) fn observe(
    root: &Path,
    check: &[String],
    overrides: &[(&str, OsString)],
    output: super::compiler_output::Output,
    stop: &dyn Fn() -> bool,
    clock: &dyn Clock,
) -> Result<Observed, Ending> {
    let report = bounded(request(root, check, overrides)?, LIMIT, stop, clock);
    match &report.end {
        End::Finished(status) => Ok(Observed {
            succeeded: status.success() || output.only_warned(status.code(), &String::from_utf8_lossy(&report.stdout)),
            printed: output.readable(
                &String::from_utf8_lossy(&report.stdout),
                &String::from_utf8_lossy(&report.stderr),
            ),
        }),
        _ => Err(unanswered(check, stop, &report)),
    }
}

fn bounded(request: Request, limit: Duration, stop: &dyn Fn() -> bool, clock: &dyn Clock) -> ait_process::Report {
    let bounds = Bounds {
        deadline: clock.now() + limit,
        grace: Duration::from_millis(200),
        settlement: Duration::from_secs(2),
        poll_interval: Duration::from_millis(20),
        stdout_limit: 4 * 1024 * 1024,
        stderr_limit: 1024 * 1024,
        stderr_tail: super::OUTPUT_TAIL,
    };
    NativeRunner.run(request, bounds, stop)
}

/// How long a check may run. The first build of a large Rust workspace takes longer than 5 minutes
/// on a busy machine, and a check that is stopped leaves a right change unverified.
const LIMIT: Duration = Duration::from_mins(15);

/// The ending of a run that gave no answer: a cancellation, or a check that did not run.
fn unanswered(check: &[String], stop: &dyn Fn() -> bool, report: &ait_process::Report) -> Ending {
    let cancelled = matches!(
        &report.end,
        End::Stopped { reason: Stop::Cancelled, cleanup: Cleanup::Verified }
    ) || matches!(&report.end, End::NotStarted { .. }) && stop();
    if cancelled {
        return Ending::Cancelled;
    }
    // The words of the ending come last: an answer keeps the end of what a check printed. The
    // standard output of an unfinished run is part of a report that was never completed.
    let printed = format!(
        "{}\n{}",
        String::from_utf8_lossy(&report.stderr),
        ending_words(&report.end)
    );
    check_not_run(check, &printed)
}

/// The program `name` of the project's own Python environment. One on `PATH` says nothing about
/// the project.
pub(super) fn of_environment(root: &Path, name: &str) -> Option<PathBuf> {
    [".venv/bin", "venv/bin"]
        .iter()
        .map(|folder| root.join(folder).join(name))
        .find(|path| path.is_file())
}

/// Whether `program` is a file in a folder of the caller's PATH, found as `run` finds it.
pub(super) fn on_path(program: &str) -> bool {
    std::env::current_dir().is_ok_and(|caller| {
        path_folders(&caller)
            .iter()
            .any(|folder| folder.join(program).is_file())
    })
}

/// The folders of the caller's PATH, each made absolute from the caller's working folder.
fn path_folders(caller: &Path) -> Vec<PathBuf> {
    std::env::var_os("PATH").map_or_else(Vec::new, |path| {
        std::env::split_paths(&path)
            .map(|folder| caller.join(folder))
            .collect()
    })
}

/// Relative PATH entries retain the caller's meaning after entering the target workspace. Each of
/// `overrides` replaces the caller's value of its variable.
fn request(root: &Path, check: &[String], overrides: &[(&str, OsString)]) -> Result<Request, Ending> {
    let (program, arguments) = check
        .split_first()
        .ok_or_else(|| check_not_run(check, "empty compiler invocation"))?;
    let caller = std::env::current_dir().map_err(|error| check_not_run(check, &error.to_string()))?;
    let mut environment: BTreeMap<OsString, OsString> = std::env::vars_os().collect();
    let folders = path_folders(&caller);
    let resolved = folders
        .iter()
        .map(|folder| folder.join(program))
        .find(|path| path.is_file())
        .ok_or_else(|| Ending::Unavailable(crate::describe::missing_program(program)))?;
    let path = std::env::join_paths(&folders).map_err(|error| check_not_run(check, &error.to_string()))?;
    environment.insert(OsString::from("PATH"), path);
    environment.extend(
        overrides
            .iter()
            .map(|(name, value)| (OsString::from(name), value.clone())),
    );
    let resolved = if program == "tsrs"
        && environment
            .get(std::ffi::OsStr::new("TSRS_BINARY"))
            .is_none_or(|path| path.is_empty())
    {
        crate::session::native_beside(&resolved).unwrap_or(resolved)
    } else {
        resolved
    };
    Ok(Request {
        program: resolved.into_os_string(),
        args: arguments
            .iter()
            .map(|argument| OsString::from(argument.as_str()))
            .collect(),
        cwd: root.to_path_buf(),
        environment,
        stdin: Input::Closed,
    })
}

/// How the compiler ended, as a person reads it.
fn ending_words(end: &End) -> String {
    match end {
        End::Finished(status) => status.code().map_or_else(
            || "the compiler was ended by a signal".to_owned(),
            |code| format!("the compiler ended with exit status {code}"),
        ),
        End::Stopped { reason: Stop::TimedOut, cleanup: Cleanup::Verified } => {
            format!(
                "the check ran past {} s and was stopped; what it built is kept, so a second run is shorter",
                LIMIT.as_secs()
            )
        }
        End::Stopped { reason: Stop::Overflow { .. }, cleanup: Cleanup::Verified } => {
            "the check printed more than Code Belt reads and was stopped".to_owned()
        }
        other => format!("{other:?}"),
    }
}

/// The most files of a check that an answer names. The rest are a count: a project with no config
/// is checked by a list of all its files.
const FILES_SHOWN: usize = 3;

/// The words of a check as an answer shows them.
pub(super) fn shown(check: &[String]) -> String {
    let files = check
        .iter()
        .rev()
        .take_while(|word| word.starts_with("./"))
        .count();
    let more = files.saturating_sub(FILES_SHOWN);
    let words = check
        .iter()
        .take(check.len() - more)
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join(" ");
    match more {
        0 => words,
        1 => format!("{words} and 1 more file"),
        _ => format!("{words} and {more} more files"),
    }
}

pub(super) fn check_not_run(check: &[String], printed: &str) -> Ending {
    let redacted = ait_core::redact::redact(printed);
    let text = redacted.text();
    let start = text.len().saturating_sub(super::OUTPUT_TAIL);
    let tail = text
        .char_indices()
        .find(|(at, _)| *at >= start)
        .map_or("", |(at, _)| &text[at..]);
    let output = match super::diagnostics::summary(text) {
        Some(summary) => format!("{summary}\n{}", tail.trim()),
        None => tail.trim().to_owned(),
    };
    super::refused(ChangeRefusal::CheckNotRun { check: shown(check), output }).into()
}

#[cfg(test)]
#[path = "process_tests.rs"]
mod tests;
