use crate::{Bounds, Cleanup, End, Input, Report, Request, Runner, Stop, Usage};
use rustix::{
    io::Errno,
    process::{Pid, Signal, WaitId, WaitIdOptions, kill_process_group, test_kill_process_group, waitid},
};
use std::{
    collections::BTreeMap,
    ffi::OsString,
    io,
    os::unix::process::CommandExt,
    path::PathBuf,
    process::{Child, Command, ExitStatus, Stdio},
    thread,
    time::Instant,
};
use wait4::Wait4;

/// Unix implementation. Escaped descendants are outside its containment boundary.
#[derive(Debug)]
pub struct NativeRunner;

pub(super) fn signal(pid: Pid, signal: Signal) -> io::Result<()> {
    match kill_process_group(pid, signal) {
        Ok(()) | Err(Errno::SRCH) => Ok(()),
        Err(error) => Err(error.into()),
    }
}

impl Runner for NativeRunner {
    fn run(&self, request: Request, bounds: Bounds, cancelled: &dyn Fn() -> bool) -> Report {
        let started = Instant::now();
        let mut report = Report {
            end: End::NotStarted { reason: String::new() },
            stdout: Vec::new(),
            stderr: Vec::new(),
            stderr_truncated: false,
            stdout_bytes: 0,
            stderr_bytes: 0,
            elapsed: std::time::Duration::ZERO,
            usage: None,
        };
        if let Some(reason) = refusal(bounds, cancelled(), started) {
            report.end = End::NotStarted { reason: reason.to_owned() };
            report.elapsed = started.elapsed();
            return report;
        }
        let (mut command, bytes) = command(request);
        if let Some(reason) = refusal(bounds, cancelled(), Instant::now()) {
            report.end = End::NotStarted { reason: reason.to_owned() };
        } else {
            match command.spawn() {
                Ok(child) => supervise(child, bytes, bounds, cancelled, &mut report),
                Err(error) => report.end = End::NotStarted { reason: error.to_string() },
            }
        }
        report.elapsed = started.elapsed();
        report
    }
}

fn supervise(mut child: Child, input: Vec<u8>, bounds: Bounds, cancelled: &dyn Fn() -> bool, report: &mut Report) {
    let Some(pid) = Pid::from_raw(i32::try_from(child.id()).unwrap_or(0)) else {
        report.end = End::SupervisionFailed { reason: "invalid child PID".to_owned(), cleanup: Cleanup::Unknown };
        return;
    };
    let result = communicate(&mut child, pid, input, bounds, cancelled, report);
    if let Err(error) = result {
        let mut disk_usage = (None, None);
        sample_disk_usage(pid, &mut disk_usage);
        let cleanup = if error.raw_os_error() == Some(Errno::CHILD.raw_os_error()) {
            // The wait failed because the leader was lost. We no longer own this group ID.
            Cleanup::Unknown
        } else {
            stop_and_reap(&mut child, pid, bounds, &mut disk_usage, report).0
        };
        report.end = End::SupervisionFailed { reason: error.to_string(), cleanup };
    }
}

fn communicate(
    child: &mut Child,
    pid: Pid,
    input: Vec<u8>,
    bounds: Bounds,
    cancelled: &dyn Fn() -> bool,
    report: &mut Report,
) -> io::Result<()> {
    let mut pipes = crate::pipes::Pipes::open(child, input, bounds)?;
    let result = wait(child, pid, &mut pipes, bounds, cancelled, report);
    pipes.finish(report);
    report.end = result?;
    Ok(())
}
fn wait(
    child: &mut Child,
    pid: Pid,
    pipes: &mut crate::pipes::Pipes,
    bounds: Bounds,
    cancelled: &dyn Fn() -> bool,
    report: &mut Report,
) -> io::Result<End> {
    let mut disk_usage = (None, None);
    loop {
        sample_disk_usage(pid, &mut disk_usage);
        let stop = pipes
            .read()?
            .or_else(|| cancelled().then_some(Stop::Cancelled))
            .or_else(|| (Instant::now() >= bounds.deadline).then_some(Stop::TimedOut));
        if let Some(reason) = stop {
            return Ok(stop_and_settle(
                child,
                pid,
                pipes,
                bounds,
                &mut disk_usage,
                report,
                reason,
            ));
        }
        pipes.write()?;
        if pipes.closed() && leader_exited(pid)? {
            return Ok(finish_owned(child, pid, bounds, &mut disk_usage, report));
        }
        pipes.wait(bounds.poll_interval, bounds.deadline);
    }
}

fn leader_exited(pid: Pid) -> io::Result<bool> {
    match waitid(
        WaitId::Pid(pid),
        WaitIdOptions::EXITED | WaitIdOptions::NOHANG | WaitIdOptions::NOWAIT,
    ) {
        Ok(event) => Ok(event.is_some()),
        Err(Errno::INTR) => Ok(false),
        Err(error) => Err(error.into()),
    }
}

fn finish_owned(
    child: &mut Child,
    pid: Pid,
    bounds: Bounds,
    disk_usage: &mut (Option<u64>, Option<u64>),
    report: &mut Report,
) -> End {
    let now = Instant::now();
    let until = now.checked_add(bounds.settlement).unwrap_or(now);
    // The waitable leader still reserves the group ID. Signal before reaping it.
    let kill = signal(pid, Signal::KILL);
    let settled = reap_within(child, pid, bounds, disk_usage, report, until).and_then(|status| {
        let settled = status.filter(|_| group_gone_within(pid, bounds, until));
        signal_failure([kill], || settled.is_some()).map_or(Ok(settled), Err)
    });
    match settled {
        Ok(Some(status)) => End::Finished(status),
        Ok(None) => End::SupervisionFailed { reason: "process group did not settle".to_owned(), cleanup: Cleanup::Unknown },
        Err(error) => End::SupervisionFailed { reason: error.to_string(), cleanup: Cleanup::Failed },
    }
}

fn group_gone_within(pid: Pid, bounds: Bounds, until: Instant) -> bool {
    // After reaping, only observe the group ID. It can already have been reused.
    while test_kill_process_group(pid) != Err(Errno::SRCH) {
        if Instant::now() >= until {
            return false;
        }
        pause(bounds.poll_interval, until);
    }
    true
}

/// Ends a stopped child: the group is signalled and reaped, then the pipes are drained. Cleanup is
/// verified only when the reap succeeded and both pipes closed.
fn stop_and_settle(
    child: &mut Child,
    pid: Pid,
    pipes: &mut crate::pipes::Pipes,
    bounds: Bounds,
    disk_usage: &mut (Option<u64>, Option<u64>),
    report: &mut Report,
    reason: Stop,
) -> End {
    let (cleanup, failure) = stop_and_reap(child, pid, bounds, disk_usage, report);
    match (failure, pipes.settle(bounds)) {
        (Some(reason), _) => End::SupervisionFailed { reason, cleanup },
        (None, Ok(true)) => End::Stopped { reason, cleanup },
        (None, Ok(false)) => End::Stopped { reason, cleanup: Cleanup::Unknown },
        (None, Err(error)) => End::SupervisionFailed { reason: error.to_string(), cleanup: Cleanup::Unknown },
    }
}

/// Sleeps one poll interval, never past `until`.
pub(super) fn pause(interval: std::time::Duration, until: Instant) {
    thread::sleep(interval.min(until.saturating_duration_since(Instant::now())));
}

fn reap(
    child: &mut Child,
    pid: Pid,
    disk_usage: &mut (Option<u64>, Option<u64>),
    report: &mut Report,
) -> io::Result<Option<ExitStatus>> {
    sample_disk_usage(pid, disk_usage);
    Ok(child.try_wait4()?.map(|usage| {
        report.usage = Some(Usage {
            user: usage.rusage.utime,
            system: usage.rusage.stime,
            peak_resident_bytes: usage.rusage.maxrss,
            disk_read_bytes: disk_usage.0,
            disk_written_bytes: disk_usage.1,
        });
        usage.status
    }))
}

#[cfg(target_os = "linux")]
fn sample_disk_usage(pid: Pid, usage: &mut (Option<u64>, Option<u64>)) {
    let path = format!("/proc/{}/io", pid.as_raw_pid());
    let Ok(io) = std::fs::read_to_string(&path) else {
        return;
    };
    let sample = parse_io(&io);
    usage.0 = sample.0.or(usage.0);
    usage.1 = sample.1.or(usage.1);
}

#[cfg(target_os = "linux")]
fn parse_io(io: &str) -> (Option<u64>, Option<u64>) {
    let value = |field: &str| {
        io.lines().find_map(|line| {
            let (name, number) = line.split_once(':')?;
            (name == field)
                .then(|| number.trim().parse::<u64>().ok())
                .flatten()
        })
    };
    (value("read_bytes"), value("write_bytes"))
}

#[cfg(not(target_os = "linux"))]
const fn sample_disk_usage(_: Pid, _: &mut (Option<u64>, Option<u64>)) {}

/// Sends TERM, then KILL after the grace, and observes the reaped group absent within settlement.
/// A signal failure is retained unless the macOS zombie-group case is confirmed.
fn stop_and_reap(
    child: &mut Child,
    pid: Pid,
    bounds: Bounds,
    disk_usage: &mut (Option<u64>, Option<u64>),
    report: &mut Report,
) -> (Cleanup, Option<String>) {
    let term = signal(pid, Signal::TERM);
    thread::sleep(bounds.grace);
    // KILL is sent even when TERM failed; the first failure is the one reported.
    let kill = signal(pid, Signal::KILL);
    let until = Instant::now() + bounds.settlement;
    let reaped = match reap_within(child, pid, bounds, disk_usage, report, until) {
        Ok(status) => status.is_some(),
        Err(error) => return (Cleanup::Failed, Some(error.to_string())),
    };
    let gone = reaped && group_gone_within(pid, bounds, until);
    let failure = signal_failure([term, kill], || gone).map(|error| error.to_string());
    match (gone, failure) {
        (false, failure) => (Cleanup::Unknown, failure),
        (true, None) => (Cleanup::Verified, None),
        (true, failure) => (Cleanup::Failed, failure),
    }
}

fn signal_failure(signals: impl IntoIterator<Item = io::Result<()>>, group_gone: impl FnOnce() -> bool) -> Option<io::Error> {
    let mut errors = signals.into_iter().filter_map(Result::err).peekable();
    let permission_denied = |error: &io::Error| error.raw_os_error() == Some(Errno::PERM.raw_os_error());
    // macOS returns EPERM for a zombie-only group. Keep the leader waitable through KILL,
    // then confirm group disappearance without signalling a potentially reused PID.
    if cfg!(target_os = "macos") && errors.peek().is_some_and(permission_denied) && group_gone() {
        return errors.find(|error| !permission_denied(error));
    }
    errors.next()
}

fn reap_within(
    child: &mut Child,
    pid: Pid,
    bounds: Bounds,
    disk_usage: &mut (Option<u64>, Option<u64>),
    report: &mut Report,
    until: Instant,
) -> io::Result<Option<ExitStatus>> {
    loop {
        if let Some(status) = reap(child, pid, disk_usage, report)? {
            return Ok(Some(status));
        }
        if Instant::now() >= until {
            return Ok(None);
        }
        pause(bounds.poll_interval, until);
    }
}

fn command(request: Request) -> (Command, Vec<u8>) {
    let mut command = owned_command(
        request.program,
        request.args,
        request.cwd,
        request.environment,
    );
    let bytes = match request.stdin {
        Input::Closed => {
            command.stdin(Stdio::null());
            Vec::new()
        }
        Input::File(file) => {
            command.stdin(file);
            Vec::new()
        }
        Input::Bytes(bytes) => {
            command.stdin(Stdio::piped());
            bytes
        }
    };
    (command, bytes)
}

pub(super) fn owned_command(
    program: OsString,
    args: Vec<OsString>,
    cwd: PathBuf,
    environment: BTreeMap<OsString, OsString>,
) -> Command {
    let mut command = Command::new(program);
    command
        .args(args)
        .current_dir(cwd)
        .env_clear()
        .envs(environment)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0);
    command
}

fn refusal(bounds: Bounds, cancelled: bool, now: Instant) -> Option<&'static str> {
    match (
        cancelled,
        now >= bounds.deadline,
        bounds.poll_interval.is_zero()
            || now
                .checked_add(bounds.grace)
                .and_then(|end| end.checked_add(bounds.settlement))
                .is_none(),
    ) {
        (true, _, _) => Some("cancelled before start"),
        (_, true, _) => Some("deadline expired before start"),
        (_, _, true) => Some("invalid temporal bounds"),
        _ => None,
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::parse_io;

    #[test]
    fn disk_byte_fields_are_read_by_name_and_absence_stays_absent() {
        let text = "rchar: 900\nwchar: 40\nread_bytes: 0\nwrite_bytes: 4096\n";
        assert_eq!(parse_io(text), (Some(0), Some(4096)));
        assert_eq!(parse_io("rchar: 900\nwchar: 40\n"), (None, None));
    }
}
