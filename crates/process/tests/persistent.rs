mod process {
    use ait_process::{ChildBounds, ChildCommand, ChildStop, OwnedChild, ReadProgress, Settlement, StartError, Stop, Stream};
    use rustix::{
        io::Errno,
        process::{Pid, test_kill_process_group},
    };
    use std::{
        collections::BTreeMap,
        path::{Path, PathBuf},
        time::{Duration, Instant},
    };

    const QUICK: Duration = Duration::from_millis(150);
    const SETTLEMENT: Duration = Duration::from_millis(350);

    const fn bounds() -> ChildBounds {
        ChildBounds {
            stdout_pending_bytes: 4,
            stderr_tail_bytes: 3,
            grace: Duration::from_millis(20),
            settlement: SETTLEMENT,
            poll_interval: Duration::from_millis(2),
        }
    }

    fn shell(script: &str) -> ChildCommand {
        ChildCommand {
            program: "/bin/sh".into(),
            args: vec!["-c".into(), script.into()],
            cwd: "/".into(),
            environment: BTreeMap::new(),
        }
    }

    fn start(script: &str, deadline: Instant) -> Result<OwnedChild, StartError> {
        OwnedChild::spawn(shell(script), bounds(), deadline, &|| false)
    }

    fn read_line(child: &mut OwnedChild, deadline: Instant) -> Result<Vec<u8>, String> {
        let mut line = Vec::new();
        for _ in 0..32 {
            let mut byte = [0];
            let count = child
                .read_until(&mut byte, deadline, &|| false)
                .map_err(|ending| format!("{ending:?}"))?;
            if count == 0 {
                return Err("fixture closed stdout before ending its line".to_owned());
            }
            line.push(byte[0]);
            if byte[0] == b'\n' {
                return Ok(line);
            }
        }
        Err("fixture did not end its line".to_owned())
    }

    fn group_absent(child: &OwnedChild) {
        let pid = i32::try_from(child.id()).ok().and_then(Pid::from_raw);
        assert_eq!(pid.map(test_kill_process_group), Some(Err(Errno::SRCH)));
    }

    fn group_present(child: &OwnedChild) {
        let pid = i32::try_from(child.id()).ok().and_then(Pid::from_raw);
        assert!(pid.is_some_and(|pid| { matches!(test_kill_process_group(pid), Ok(()) | Err(Errno::PERM)) }));
    }

    fn wait_for_file(path: &Path, deadline: Instant) {
        while !path.exists() {
            assert!(
                Instant::now() < deadline,
                "child did not create {}",
                path.display()
            );
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    struct ReleaseHelper {
        path: PathBuf,
        process_group: u32,
    }

    impl Drop for ReleaseHelper {
        fn drop(&mut self) {
            let _ = std::fs::write(&self.path, b"release");
            let Some(pid) = i32::try_from(self.process_group)
                .ok()
                .and_then(Pid::from_raw)
            else {
                return;
            };
            let deadline = Instant::now() + Duration::from_secs(1);
            while Instant::now() < deadline && test_kill_process_group(pid) != Err(Errno::SRCH) {
                std::thread::sleep(Duration::from_millis(1));
            }
        }
    }

    #[test]
    fn requested_stop_uses_the_remaining_deadline() {
        let startup = Instant::now() + Duration::from_secs(2);
        let child_bounds = ChildBounds { grace: Duration::from_secs(2), settlement: Duration::from_secs(3), ..bounds() };
        let command = shell("trap '' TERM; printf 'go\n'; exec /bin/sleep 10");
        let mut child = OwnedChild::spawn(command, child_bounds, startup, &|| false).unwrap();
        assert_eq!(read_line(&mut child, startup).unwrap(), b"go\n");
        let id = child.id();

        let started = Instant::now();
        let ending = child.stop_until(started + Duration::from_millis(30));
        let elapsed = started.elapsed();
        assert!(matches!(
            ending,
            Settlement::Stopped { reason: ChildStop::Requested, .. }
                | Settlement::Unsettled { reason: ChildStop::Requested, .. }
        ));
        assert!(
            child
                .observe_cleanup_until(Instant::now() + Duration::from_secs(2))
                .unwrap()
                .is_some()
        );
        assert_eq!(child.id(), id);
        group_absent(&child);
        assert!(
            elapsed < Duration::from_secs(1),
            "stop used its own grace: {elapsed:?}"
        );
    }

    #[rstest::rstest]
    #[case("read")]
    #[case("write")]
    #[case("finish")]
    fn shutdown_caps_protocol_waits_and_cleanup_without_extending_on_a_second_call(#[case] operation: &str) {
        let startup = Instant::now() + Duration::from_secs(3);
        let child_bounds = ChildBounds { grace: Duration::from_secs(2), settlement: Duration::from_secs(3), ..bounds() };
        let command = shell("trap '' TERM; printf 'go\\n'; exec /bin/sleep 10");
        let mut child = OwnedChild::spawn(command, child_bounds, startup, &|| false).unwrap();
        assert_eq!(read_line(&mut child, startup).unwrap(), b"go\n");
        let started = Instant::now();
        child.begin_shutdown(started + Duration::from_millis(30));
        child.begin_shutdown(startup);
        let ending = match operation {
            "read" => child
                .read_until(&mut [0; 1], startup, &|| false)
                .unwrap_err(),
            "write" => child
                .write_until(&vec![b'x'; 1 << 20], startup, &|| false)
                .unwrap_err(),
            "finish" => child.finish(startup, &|| false),
            _ => panic!("unknown protocol operation"),
        };
        assert!(matches!(
            ending,
            Settlement::Stopped { .. } | Settlement::Unsettled { .. }
        ));
        let elapsed = started.elapsed();
        assert!(
            elapsed < Duration::from_secs(1),
            "shutdown exceeded its final deadline: {elapsed:?}"
        );
        assert!(
            child
                .observe_cleanup_until(Instant::now() + Duration::from_secs(2))
                .unwrap()
                .is_some()
        );
        group_absent(&child);
    }

    #[test]
    fn exchanges_two_requests_and_reaps_the_child_after_input_closes() {
        let deadline = Instant::now() + Duration::from_secs(2);
        let mut child = start(
            "while IFS= read -r line; do printf '%s\\n' \"$line\"; done; printf abcdef >&2; exit 7",
            deadline,
        )
        .unwrap();
        child.write_until(b"first\n", deadline, &|| false).unwrap();
        assert_eq!(read_line(&mut child, deadline).unwrap(), b"first\n");
        child.write_until(b"second\n", deadline, &|| false).unwrap();
        assert_eq!(read_line(&mut child, deadline).unwrap(), b"second\n");
        assert!(matches!(child.finish(deadline, &|| false), Settlement::Exited(status) if status.code() == Some(7)));
        assert_eq!(
            child
                .observe_cleanup_until(Instant::now())
                .unwrap()
                .and_then(|status| status.code()),
            Some(7)
        );
        assert_eq!(child.stderr_tail(), b"def");
        group_absent(&child);
    }

    #[test]
    fn interrupted_reads_preserve_output_and_resume_on_the_same_child() {
        let deadline = Instant::now() + Duration::from_secs(2);
        let command = shell("printf abcdef; IFS= read -r request; [ \"$request\" = ping ] || exit 9; printf 'pong\\n'; exit 7");
        let child_bounds = ChildBounds { stdout_pending_bytes: 16, ..bounds() };
        let mut child = OwnedChild::spawn(command, child_bounds, deadline, &|| false).unwrap();
        let child_id = child.id();

        let mut prefix = [0; 2];
        assert_eq!(
            child.read_ready_until(&mut [], deadline, &|| false),
            Ok(ReadProgress::Bytes(0))
        );
        assert_eq!(
            child.read_ready_until(&mut prefix, deadline, &|| false),
            Ok(ReadProgress::Bytes(2))
        );
        assert_eq!(&prefix, b"ab");
        assert_eq!(
            child.read_ready_until(&mut [0; 1], deadline, &|| true),
            Ok(ReadProgress::Interrupted(Stop::Cancelled))
        );
        assert_eq!(child.id(), child_id);

        let mut remainder = [0; 4];
        assert_eq!(
            child.read_ready_until(&mut remainder, deadline, &|| false),
            Ok(ReadProgress::Bytes(4))
        );
        assert_eq!(&remainder, b"cdef");
        let read_deadline = Instant::now() + QUICK;
        assert_eq!(
            child.read_ready_until(&mut [0; 1], read_deadline, &|| false),
            Ok(ReadProgress::Interrupted(Stop::TimedOut))
        );
        assert_eq!(child.id(), child_id);

        child.write_until(b"ping\n", deadline, &|| false).unwrap();
        assert_eq!(read_line(&mut child, deadline).unwrap(), b"pong\n");
        assert_eq!(
            child.read_ready_until(&mut [0; 1], deadline, &|| false),
            Ok(ReadProgress::Eof)
        );
        assert!(matches!(
            child.finish(deadline, &|| false),
            Settlement::Exited(status) if status.code() == Some(7)
        ));
        group_absent(&child);
    }

    #[test]
    fn observes_cleanup_on_the_same_owner_and_preserves_live_protocol_bytes() {
        let folder = tempfile::tempdir().unwrap();
        let release = folder.path().join("release");
        let signal_received = folder.path().join("signal-received");
        let mut command = shell(
            r"printf 'frame\n'
: > protocol-ready
(
    trap ': > signal-received' TERM
    : > helper-ready
    while [ ! -e release ]; do /bin/sleep 0.01; done
) >/dev/null 2>&1 &
exit 0",
        );
        command.cwd = folder.path().to_owned();
        let deadline = Instant::now() + Duration::from_secs(3);
        let mut child = OwnedChild::spawn(command, bounds(), deadline, &|| false).unwrap();
        let release_guard = ReleaseHelper { path: release.clone(), process_group: child.id() };

        wait_for_file(&folder.path().join("protocol-ready"), deadline);
        wait_for_file(&folder.path().join("helper-ready"), deadline);
        let live_observation = child.observe_cleanup_until(Instant::now() + QUICK);
        assert_eq!(read_line(&mut child, deadline).unwrap(), b"frame\n");
        let error = live_observation.unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::InvalidInput);

        let initial = child.finish(deadline, &|| false);
        let original_status = match &initial {
            Settlement::Unsettled { reason: ChildStop::Requested, status: Some(status), .. } if status.success() => *status,
            other => panic!("expected a recorded unsettled ending, got {other:?}"),
        };
        group_present(&child);

        let pending_deadline = Instant::now() + QUICK;
        assert_eq!(child.observe_cleanup_until(pending_deadline).unwrap(), None);
        assert!(Instant::now() >= pending_deadline);
        group_present(&child);
        assert!(!signal_received.exists());

        std::fs::write(&release, b"release").unwrap();
        let observed = child
            .observe_cleanup_until(Instant::now() + Duration::from_secs(2))
            .unwrap()
            .expect("cleanup was observed after releasing the helper");
        assert_eq!(observed, original_status);
        group_absent(&child);
        assert_eq!(child.finish(deadline, &|| false), initial);
        drop(release_guard);
    }

    #[test]
    fn blocked_stdin_stops_and_reaps_within_the_same_deadline_and_settlement() {
        let start_at = Instant::now();
        let deadline = start_at + Duration::from_millis(400);
        let mut child = start(
            "trap '' TERM; printf 'ready\\n'; exec /bin/sleep 5",
            deadline,
        )
        .unwrap();
        assert_eq!(read_line(&mut child, deadline).unwrap(), b"ready\n");
        let bytes = vec![b'x'; 2 * 1024 * 1024];
        let ending = child.write_until(&bytes, deadline, &|| false).unwrap_err();
        assert!(matches!(
            ending,
            Settlement::Stopped { reason: ChildStop::Operation(Stop::TimedOut), .. }
        ));
        assert_eq!(child.stop(), ending);
        assert!(Instant::now() >= deadline);
        assert!(start_at.elapsed() < Duration::from_millis(400) + SETTLEMENT + Duration::from_millis(250));
        group_absent(&child);
    }

    #[path = "settlement.rs"]
    mod settlement;

    #[test]
    fn excess_stdout_while_writing_stops_the_child_and_bounds_diagnostics() {
        let deadline = Instant::now() + Duration::from_secs(2);
        let mut child = start(
            "printf 012345 >&2; printf abcde; exec /bin/sleep 5",
            deadline,
        )
        .unwrap();
        let ending = child
            .write_until(&vec![b'x'; 2 * 1024 * 1024], deadline, &|| false)
            .unwrap_err();
        assert!(matches!(
            ending,
            Settlement::Stopped { reason: ChildStop::Operation(Stop::Overflow { stream: Stream::Stdout, limit: 4 }), .. }
        ));
        assert_eq!(child.stderr_tail(), b"345");
        group_absent(&child);
    }

    #[test]
    fn expired_budget_and_cancellation_spawn_no_child() {
        let folder = tempfile::tempdir().unwrap();
        let mut command = shell("touch marker");
        command.cwd = folder.path().to_owned();
        assert!(matches!(
            OwnedChild::spawn(command, bounds(), Instant::now(), &|| false),
            Err(StartError::Deadline)
        ));
        let mut command = shell("touch marker");
        command.cwd = folder.path().to_owned();
        assert!(matches!(
            OwnedChild::spawn(command, bounds(), Instant::now() + QUICK, &|| true),
            Err(StartError::Cancelled)
        ));
        assert!(!folder.path().join("marker").exists());
    }
}
