use ait_process::{Bounds, Cleanup, End, Input, NativeRunner, Request, Runner, Stop, Stream};
#[path = "process/image.rs"]
mod image;
use std::{
    collections::BTreeMap,
    ffi::OsString,
    time::{Duration, Instant},
};

#[cfg(target_os = "linux")]
#[test]
fn a_missing_user_slice_refuses_before_the_command_starts() {
    use ait_process::{ChildCommand, UserScope};
    use std::num::NonZeroU64;

    let root = tempfile::tempdir().expect("scope fixture");
    let name = root
        .path()
        .file_name()
        .expect("fixture name")
        .to_string_lossy();
    let scope = UserScope::new(
        ChildCommand {
            program: "/bin/sh".into(),
            args: vec!["-c".into(), "printf forbidden > launched".into()],
            cwd: root.path().to_owned(),
            environment: std::env::vars_os().collect(),
        },
        &format!("missing-slice-{name}.scope"),
        &format!("missing-slice-{name}.slice"),
        NonZeroU64::new(64 * 1024 * 1024).expect("memory ceiling"),
    )
    .expect("pure scope preparation");
    let error = scope
        .spawn()
        .expect_err("the slice has no native configuration");
    assert_eq!(error.kind(), std::io::ErrorKind::NotFound);
    assert!(error.to_string().contains("owned_user_slice_unavailable"));
    assert!(!root.path().join("launched").exists());
}

fn bounds() -> Bounds {
    Bounds {
        deadline: Instant::now() + Duration::from_secs(2),
        grace: Duration::from_millis(20),
        settlement: Duration::from_millis(100),
        poll_interval: Duration::from_millis(1),
        stdout_limit: 100_000,
        stderr_limit: 100_000,
        stderr_tail: 16,
    }
}
fn request(script: &str) -> Request {
    Request {
        program: "/bin/sh".into(),
        args: vec!["-c".into(), script.into()],
        cwd: "/".into(),
        environment: BTreeMap::new(),
        stdin: Input::Closed,
    }
}
#[cfg(target_os = "linux")]
#[test]
fn an_exit_after_the_output_ends_is_noticed_before_the_poll_interval() {
    let started = Instant::now();
    let report = NativeRunner.run(
        request("exec >&- 2>&-; sleep 0.1; exit 3"),
        Bounds { deadline: started + Duration::from_secs(30), poll_interval: Duration::from_secs(10), ..bounds() },
        &|| false,
    );
    assert!(matches!(report.end, End::Finished(status) if status.code() == Some(3)));
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "{:?}",
        started.elapsed()
    );
}

#[test]
fn binary_output_and_nonzero_exit_are_finished() {
    let report = NativeRunner.run(
        request("printf '\\377'; printf diagnostic >&2; exit 7"),
        bounds(),
        &|| false,
    );
    assert!(matches!(report.end, End::Finished(status) if status.code()==Some(7)));
    assert_eq!(report.stdout, [255]);
    assert_eq!(report.stderr, b"diagnostic");
    assert!(report.usage.is_some());
}

#[test]
fn finished_waits_for_a_helper_with_redirected_output() {
    use rustix::{
        io::Errno,
        process::{Pid, test_kill_process_group},
    };

    let mut limits = bounds();
    limits.settlement = Duration::from_secs(1);
    let report = NativeRunner.run(
        request("sleep 5 </dev/null >/dev/null 2>&1 & printf '%s' \"$$\"; printf diagnostic >&2; exit 7"),
        limits,
        &|| false,
    );
    let group = std::str::from_utf8(&report.stdout)
        .unwrap()
        .parse()
        .ok()
        .and_then(Pid::from_raw)
        .expect("the leader's process group ID");
    assert_eq!(test_kill_process_group(group), Err(Errno::SRCH));
    assert!(matches!(report.end, End::Finished(status) if status.code() == Some(7)));
    assert_eq!(report.stderr, b"diagnostic");
    assert!(report.usage.is_some());
}
#[test]
fn both_pipes_are_drained_without_deadlock() {
    let report = NativeRunner.run(
        request("head -c 90000 /dev/zero >&2; printf ok"),
        bounds(),
        &|| false,
    );
    assert!(matches!(report.end, End::Finished(status) if status.success()));
    assert_eq!(report.stdout, b"ok");
    assert_eq!(report.stderr_bytes, 90000);
    assert_eq!(report.stderr, [0; 16]);
    assert!(report.stderr_truncated);
}
#[test]
fn missing_program_never_starts() {
    let mut req = request("");
    req.program = OsString::from("/no/such/ait-program");
    assert!(matches!(
        NativeRunner.run(req, bounds(), &|| false).end,
        End::NotStarted { .. }
    ));
}
#[test]
fn cancelled_before_spawn_has_no_effect() {
    let folder = tempfile::tempdir().expect("test folder");
    let mut req = request("touch forbidden");
    req.cwd = folder.path().to_owned();
    let report = NativeRunner.run(req, bounds(), &|| true);
    assert!(!folder.path().join("forbidden").exists());
    assert!(matches!(report.end, End::NotStarted { .. }));
    assert!(report.usage.is_none());
}
#[test]
fn hung_group_is_killed_and_reaped() {
    let mut limits = bounds();
    limits.deadline = Instant::now() + Duration::from_millis(30);
    let report = NativeRunner.run(request("trap '' TERM; sleep 30 & wait"), limits, &|| false);
    assert!(matches!(
        report.end,
        End::Stopped { reason: Stop::TimedOut, cleanup: Cleanup::Verified }
    ));
    assert!(report.usage.is_some());
    assert!(report.elapsed < Duration::from_secs(1));
}
#[test]
fn timeout_reaps_a_child_that_exits_on_term() {
    use rustix::{
        io::Errno,
        process::{Pid, test_kill_process_group},
    };

    let mut limits = bounds();
    limits.deadline = Instant::now() + Duration::from_millis(200);
    limits.grace = Duration::from_millis(100);
    let report = NativeRunner.run(
        request("printf '%s' \"$$\"; exec /bin/sleep 30"),
        limits,
        &|| false,
    );
    let pid = std::str::from_utf8(&report.stdout)
        .ok()
        .and_then(|text| text.parse().ok())
        .and_then(Pid::from_raw)
        .expect("child reported its PID before its deadline");
    assert_eq!(test_kill_process_group(pid), Err(Errno::SRCH));
    assert!(report.usage.is_some());
    assert!(
        matches!(
            report.end,
            End::Stopped { reason: Stop::TimedOut, cleanup: Cleanup::Verified }
        ),
        "{:?}",
        report.end
    );
}
#[test]
fn exited_parent_does_not_leave_its_pipe_holder() {
    let mut limits = bounds();
    limits.deadline = Instant::now() + Duration::from_millis(30);
    let report = NativeRunner.run(request("sleep 30 & exit 0"), limits, &|| false);
    assert!(matches!(
        report.end,
        End::Stopped { reason: Stop::TimedOut, cleanup: Cleanup::Verified }
    ));
}
#[rstest::rstest]
#[case::stdout("printf abcde", Stream::Stdout, b"abcd".as_slice())]
#[case::stderr_binary("printf '\\377abcde' >&2", Stream::Stderr, b"bcde".as_slice())]
fn overflow_is_never_success(#[case] script: &str, #[case] stream: Stream, #[case] expected: &[u8]) {
    let mut limits = bounds();
    limits.stdout_limit = 4;
    limits.stderr_limit = 4;
    let report = NativeRunner.run(request(script), limits, &|| false);
    assert!(matches!(report.end,End::Stopped{reason:Stop::Overflow{stream:actual,limit:4},..} if actual==stream));
    let actual = match stream {
        Stream::Stdout => report.stdout,
        Stream::Stderr => report.stderr,
    };
    assert_eq!(actual, expected);
}
#[test]
fn signal_exit_is_finished_with_signal_status() {
    use std::os::unix::process::ExitStatusExt;
    let report = NativeRunner.run(request("kill -TERM $$"), bounds(), &|| false);
    assert!(matches!(report.end,End::Finished(status) if status.signal()==Some(15)));
}

#[test]
fn stdin_and_outputs_progress_together() {
    let mut req = request("cat");
    req.stdin = Input::Bytes(vec![b'x'; 90000]);
    let report = NativeRunner.run(req, bounds(), &|| false);
    assert!(matches!(report.end,End::Finished(status) if status.success()));
    assert_eq!(report.stdout, vec![b'x'; 90000]);
}

#[test]
fn a_ready_pipe_is_not_throttled_by_the_cancellation_interval() {
    // A 256 KiB reply takes at least 32 reads. Sleeping 100 ms per read
    // would exhaust the two-second deadline even with a ready child.
    let bytes = vec![b'X'; 256 * 1024];
    let mut req = request("cat");
    req.stdin = Input::Bytes(bytes.clone());
    let mut limits = bounds();
    limits.poll_interval = Duration::from_millis(100);
    limits.stdout_limit = bytes.len();
    let report = NativeRunner.run(req, limits, &|| false);
    assert!(
        matches!(report.end, End::Finished(status) if status.success()),
        "{:?}",
        report.end
    );
    assert_eq!(report.stdout, bytes);
}

#[test]
fn cancellation_after_ready_stops_within_allowance() {
    let folder = tempfile::tempdir().expect("test folder");
    let ready = folder.path().join("ready");
    let mut req = request("printf ready > ready; trap '' TERM; sleep 30 & wait");
    req.cwd = folder.path().to_owned();
    let report = NativeRunner.run(req, bounds(), &|| ready.exists());
    assert!(ready.exists());
    assert!(matches!(
        report.end,
        End::Stopped { reason: Stop::Cancelled, cleanup: Cleanup::Verified }
    ));
    assert!(report.elapsed < Duration::from_secs(1));
}
#[test]
fn broken_stdin_is_supervision_failure() {
    let mut req = request("exec 0<&-; sleep 0.1");
    req.stdin = Input::Bytes(vec![1; 100_000]);
    let report = NativeRunner.run(req, bounds(), &|| false);
    assert!(matches!(report.end, End::SupervisionFailed { .. }));
}

#[test]
fn explicit_environment_is_the_only_environment() {
    let mut req = request("printf '%s:%s' \"$AIT_PROCESS_VALUE\" \"${HOME-unset}\"");
    req.environment
        .insert("AIT_PROCESS_VALUE".into(), "kept".into());
    let report = NativeRunner.run(req, bounds(), &|| false);
    assert!(matches!(report.end,End::Finished(status) if status.success()));
    assert_eq!(report.stdout, b"kept:unset");
}

#[test]
fn file_stdin_is_read_from_the_open_handle() {
    use std::io::{Seek, Write};
    let mut file = tempfile::tempfile().expect("input file");
    file.write_all(b"file bytes").expect("input bytes");
    file.rewind().expect("rewind");
    let mut req = request("cat");
    req.stdin = Input::File(file);
    let report = NativeRunner.run(req, bounds(), &|| false);
    assert!(matches!(report.end,End::Finished(status) if status.success()));
    assert_eq!(report.stdout, b"file bytes");
}

#[test]
fn escaped_pipe_holder_makes_cleanup_unknown() {
    let folder = tempfile::tempdir().expect("test folder");
    let release = folder.path().join("release");
    let done = folder.path().join("done");
    let ready = folder.path().join("ready");
    let mut req = request("");
    req.program = "/usr/bin/python3".into();
    req.args = vec![
        "-c".into(),
        r"import os,time
pid=os.fork()
if pid:
    os._exit(0)
os.setsid()
open('ready','w').close()
while not os.path.exists('release'):
    time.sleep(0.001)
open('done','w').close()
"
        .into(),
    ];
    req.cwd = folder.path().to_owned();
    let mut limits = bounds();
    limits.settlement = Duration::from_millis(20);
    let report = NativeRunner.run(req, limits, &|| ready.exists());
    // Cleanup is owned outside the killed parent and runs even if the assertion fails.
    std::fs::write(release, b"").expect("release escaped fixture");
    let until = Instant::now() + Duration::from_secs(2);
    while !done.exists() && Instant::now() < until {
        std::thread::yield_now();
    }
    assert!(
        ready.exists(),
        "escaped fixture established its new session"
    );
    assert!(done.exists(), "escaped fixture acknowledged cleanup");
    assert!(matches!(
        report.end,
        End::Stopped { reason: Stop::Cancelled, cleanup: Cleanup::Unknown }
    ));
}

#[rstest::rstest]
#[case::zero_output_limit(0, "", b"".as_slice())]
#[case::exact_output_limit(4, "abcd", b"abcd".as_slice())]
fn output_at_the_limit_finishes(#[case] limit: usize, #[case] output: &str, #[case] expected: &[u8]) {
    let mut req = request("");
    req.program = "/bin/echo".into();
    req.args = vec!["-n".into(), output.into()];
    let mut limits = bounds();
    limits.stdout_limit = limit;
    let report = NativeRunner.run(req, limits, &|| false);
    assert!(matches!(report.end,End::Finished(status) if status.success()));
    assert_eq!(report.stdout, expected);
    assert_eq!(
        report.stdout_bytes,
        u64::try_from(expected.len()).expect("length")
    );
}
#[rstest::rstest]
#[case::expired(|mut bounds: Bounds| { bounds.deadline=Instant::now(); bounds })]
#[case::unrepresentable(|mut bounds: Bounds| { bounds.settlement=Duration::MAX; bounds })]
#[case::zero_poll(|mut bounds: Bounds| { bounds.poll_interval=Duration::ZERO; bounds })]
fn inadmissible_time_starts_nothing(#[case] change: fn(Bounds) -> Bounds) {
    let folder = tempfile::tempdir().expect("test folder");
    let mut req = request("touch forbidden");
    req.cwd = folder.path().to_owned();
    let report = NativeRunner.run(req, change(bounds()), &|| false);
    assert!(matches!(report.end, End::NotStarted { .. }));
    assert!(!folder.path().join("forbidden").exists());
    assert!(report.usage.is_none());
}

#[test]
fn cancellation_during_preparation_starts_no_child() {
    use std::cell::Cell;
    let calls = Cell::new(0);
    let cancelled = || {
        let seen = calls.get();
        calls.set(seen + 1);
        seen > 0
    };
    let folder = tempfile::tempdir().expect("test folder");
    let mut req = request("touch forbidden");
    req.cwd = folder.path().to_owned();
    let report = NativeRunner.run(req, bounds(), &cancelled);
    assert!(
        matches!(report.end, End::NotStarted { .. }),
        "{:?}",
        report.end
    );
    assert!(!folder.path().join("forbidden").exists());
    assert!(report.usage.is_none());
}

#[cfg(target_os = "linux")]
#[test]
fn linux_usage_calibrates_memory_cpu_and_disk_write() {
    let folder = tempfile::tempdir().expect("test folder");
    let mut req = request("");
    req.program = "/usr/bin/python3".into();
    req.args = vec![
        "-c".into(),
        r"import os, time
data = bytearray(4 * 1024 * 1024)
start = time.process_time()
while time.process_time() - start < 0.04:
    pass
with open('bytes.bin', 'wb') as file:
    file.write(data)
    file.flush()
    os.fsync(file.fileno())
"
        .into(),
    ];
    req.cwd = folder.path().to_owned();

    let report = NativeRunner.run(req, bounds(), &|| false);
    assert!(matches!(report.end, End::Finished(status) if status.success()));
    let usage = report.usage.expect("a reaped child has resource usage");
    assert_eq!(
        std::fs::metadata(folder.path().join("bytes.bin"))
            .unwrap()
            .len(),
        4 * 1024 * 1024
    );
    assert!(
        usage.peak_resident_bytes >= 4 * 1024 * 1024,
        "peak memory was {} bytes",
        usage.peak_resident_bytes
    );
    // The program spins on `time.process_time()`, a system call whose split between user and
    // system time varies from run to run, so only their sum is the CPU that it spent.
    assert!(
        usage.user + usage.system >= Duration::from_millis(20),
        "CPU was {:?} user and {:?} system",
        usage.user,
        usage.system
    );
    assert!(
        usage
            .disk_written_bytes
            .is_some_and(|bytes| bytes >= 4 * 1024 * 1024),
        "disk write bytes must account for the known file: {:?}",
        usage.disk_written_bytes
    );
}

/// A caller that points `XDG_RUNTIME_DIR` at a folder of its own, as Gates' proofs do, still
/// reaches the user manager, the launched program keeps the caller's value or its absence, and a
/// `$` in an argument reaches the program as written.
#[cfg(target_os = "linux")]
#[test]
fn a_caller_runtime_folder_neither_blocks_the_launch_nor_reaches_the_program() {
    let scratch = tempfile::tempdir().expect("scratch folder");
    let manager = ait_process::user_manager_runtime_dir();
    for caller in [
        Some(scratch.path().as_os_str()),
        None,
        Some(manager.as_os_str()),
    ] {
        let (program, args) = ait_process::user_manager_argv(
            &[
                "--scope".into(),
                "--quiet".into(),
                "--slice=app-heavy.slice".into(),
            ],
            caller,
            "/bin/sh".into(),
            vec![
                "-c".into(),
                "printf '%s\\n' \"${XDG_RUNTIME_DIR-unset}\"; cat /proc/self/cgroup".into(),
            ],
        );
        let mut command = std::process::Command::new(program);
        command.args(args).env_remove("XDG_RUNTIME_DIR");
        if let Some(value) = caller {
            command.env("XDG_RUNTIME_DIR", value);
        }
        let output = command.output().expect("the launcher starts");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{caller:?}: {stderr}");
        let text = String::from_utf8(output.stdout).expect("text");
        let expected = caller.map_or_else(|| "unset".into(), |value| value.to_string_lossy());
        assert_eq!(text.lines().next(), Some(expected.as_ref()), "{caller:?}");
        assert!(text.contains("/app-heavy.slice/"), "{caller:?}: {text}");
    }
}
