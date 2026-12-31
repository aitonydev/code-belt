use super::*;
use std::process::Command;

#[test]
fn leader_exit_does_not_end_the_budget_while_a_descendant_holds_stdout() {
    let launch = Instant::now() + Duration::from_secs(2);
    let mut child = start("/bin/sleep 5 & printf '%s\\n' \"$!\"; exit 7", launch).unwrap();
    let pid: i32 = String::from_utf8(read_line(&mut child, launch).unwrap())
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    let deadline = Instant::now() + QUICK;
    let ending = child.finish(deadline, &|| false);
    assert!(Instant::now() >= deadline);
    let status = Command::new("/bin/ps")
        .args(["-o", "stat=", "-p", &pid.to_string()])
        .output()
        .unwrap();
    let state = String::from_utf8(status.stdout).unwrap();
    assert!(
        state.trim().is_empty() || state.trim().starts_with('Z'),
        "owned descendant still running in state {state:?}"
    );
    match ending {
        Settlement::Stopped { reason: ChildStop::Operation(Stop::TimedOut), status } => {
            assert_eq!(status.code(), Some(7));
            group_absent(&child);
        }
        Settlement::Unsettled { pid, reason: ChildStop::Operation(Stop::TimedOut), status: Some(status), .. } => {
            // An orphan zombie can keep the group visible on a host whose init has not reaped it.
            assert_eq!(pid, child.id());
            assert_eq!(status.code(), Some(7));
        }
        other => panic!("unexpected ending: {other:?}"),
    }
}

#[test]
fn an_escaped_pipe_holder_reports_unsettled_after_reaping_the_leader() {
    let folder = tempfile::tempdir().unwrap();
    let mut command = shell("");
    command.program = "/usr/bin/python3".into();
    command.cwd = folder.path().to_owned();
    command.args = vec![
        "-c".into(),
        r"
import os,time
if os.fork():
    os._exit(7)
os.setsid()
print('ready', flush=True)
until = time.monotonic() + 5
while time.monotonic() < until and not os.path.exists('release'):
    time.sleep(.01)
open('done','w').close()
"
        .into(),
    ];
    let launch = Instant::now() + Duration::from_secs(2);
    let mut child = OwnedChild::spawn(command, bounds(), launch, &|| false).unwrap();
    assert_eq!(read_line(&mut child, launch).unwrap(), b"ready\n");
    let started = Instant::now();
    let ending = child.stop();
    std::fs::write(folder.path().join("release"), b"").unwrap();
    let done = folder.path().join("done");
    while !done.exists() && started.elapsed() < Duration::from_secs(2) {
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(
        done.exists(),
        "the escaped fixture acknowledged its release"
    );
    assert!(
        matches!(ending, Settlement::Unsettled { pid, reason: ChildStop::Requested, status: Some(status), .. } if pid == child.id() && status.code() == Some(7))
    );
    group_absent(&child);
}

#[test]
fn cancellation_observed_after_spawn_returns_the_settled_owner() {
    let calls = std::cell::Cell::new(0);
    let cancelled = || {
        calls.set(calls.get() + 1);
        calls.get() == 2
    };
    let deadline = Instant::now() + Duration::from_secs(2);
    let error = OwnedChild::spawn(shell("exec /bin/sleep 5"), bounds(), deadline, &cancelled).unwrap_err();
    let StartError::Started { ending, owner } = error else {
        panic!("unexpected start error: {error:?}");
    };
    assert!(matches!(
        ending,
        Settlement::Stopped { reason: ChildStop::Operation(Stop::Cancelled), .. }
    ));
    group_absent(&owner);
}

#[rstest::rstest]
#[case::child_timeout(
    "sleep 1.35; printf 'expired\\n'; exit 2",
    Duration::ZERO,
    Some("expired\n"),
    2
)]
#[case::supervisor_timeout(
    "sleep 1.35; printf 'expired\\n'; exit 2",
    Duration::from_millis(1950),
    None,
    2
)]
#[case::normal_reply(
    "printf 'answered\\n'; exit 0",
    Duration::from_millis(1950),
    Some("answered\n"),
    0
)]
fn startup_and_child_work_share_the_outer_deadline(
    #[case] reply: &str,
    #[case] acquisition: Duration,
    #[case] line: Option<&str>,
    #[case] exit: i32,
) {
    let deadline = Instant::now() + Duration::from_millis(2550);
    std::thread::sleep(acquisition);
    let script = format!("IFS= read -r request; {reply}");
    let mut child = start(&script, deadline).unwrap();
    child
        .write_until(b"request\n", deadline, &|| false)
        .unwrap();
    if let Some(line) = line {
        assert_eq!(read_line(&mut child, deadline).unwrap(), line.as_bytes());
        assert!(matches!(child.finish(deadline, &|| false), Settlement::Exited(status) if status.code() == Some(exit)));
        group_absent(&child);
    } else {
        let result = child.read_until(&mut [0], deadline, &|| false).unwrap_err();
        // If the wrapper dies before it can reap sleep, a zombie can keep the group visible.
        assert!(matches!(
            result,
            Settlement::Stopped { reason: ChildStop::Operation(Stop::TimedOut), .. }
                | Settlement::Unsettled { reason: ChildStop::Operation(Stop::TimedOut), status: Some(_), .. }
        ));
    }
}
