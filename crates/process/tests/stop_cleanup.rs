#[cfg(target_os = "linux")]
mod process {
    use ait_process::{Bounds, Cleanup, End, Input, NativeRunner, Request, Runner, Stop, Stream};
    use ait_process::{ChildBounds, ChildCommand, OwnedChild, Settlement};
    use rustix::{
        io::Errno,
        process::{Pid, test_kill_process_group},
    };
    use std::{
        collections::BTreeMap,
        time::{Duration, Instant},
    };

    #[rstest::rstest]
    #[case::cancelled(Stop::Cancelled)]
    #[case::timed_out(Stop::TimedOut)]
    #[case::overflowed(Stop::Overflow { stream: Stream::Stdout, limit: 0 })]
    fn stopped_cleanup_is_unknown_until_the_owned_group_is_absent(#[case] reason: Stop) {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        let until = Instant::now() + Duration::from_secs(10);
        let command = ChildCommand {
            program: "/usr/bin/python3".into(),
            args: vec!["-c".into(), CONTROLLER.into()],
            cwd: root.to_owned(),
            environment: BTreeMap::new(),
        };
        let child_bounds = ChildBounds {
            stdout_pending_bytes: 1024,
            stderr_tail_bytes: 4096,
            grace: Duration::from_secs(1),
            settlement: Duration::from_secs(2),
            poll_interval: Duration::from_millis(2),
        };
        let mut parent = OwnedChild::spawn(command, child_bounds, until, &|| false).unwrap();
        let mut marker = [0];
        assert_eq!(parent.read_until(&mut marker, until, &|| false).unwrap(), 1);
        assert_eq!(&marker, b"R");
        let target = Request {
            program: "/usr/bin/python3".into(),
            args: vec!["-c".into(), LEADER.into()],
            cwd: root.to_owned(),
            environment: BTreeMap::new(),
            stdin: Input::Closed,
        };
        let limits = Bounds {
            deadline: Bounds::deadline_after(Duration::from_secs(2)),
            grace: Duration::from_millis(20),
            settlement: Duration::from_millis(100),
            poll_interval: Duration::from_millis(1),
            stdout_limit: usize::from(!matches!(reason, Stop::Overflow { .. })),
            stderr_limit: 100_000,
            stderr_tail: 16,
        };
        let report = NativeRunner.run(target, limits, &|| {
            reason == Stop::Cancelled && root.join("joined").exists()
        });
        let group = std::fs::read_to_string(root.join("group")).unwrap();
        let group = Pid::from_raw(group.parse().unwrap()).unwrap();
        let still_present = test_kill_process_group(group);
        parent.write_until(b"X", until, &|| false).unwrap();
        assert_eq!(parent.read_until(&mut marker, until, &|| false).unwrap(), 1);
        assert_eq!(&marker, b"D");
        assert!(matches!(parent.finish(until, &|| false), Settlement::Exited(status) if status.success()));
        assert_eq!(test_kill_process_group(group), Err(Errno::SRCH));
        assert!(still_present.is_ok());
        assert!(
            matches!(report.end, End::Stopped { reason: actual, cleanup: Cleanup::Unknown } if actual == reason),
            "{:?}",
            report.end
        );
    }

    const LEADER: &str = r"
import os,signal,socket,sys
with socket.socket(socket.AF_UNIX) as connection:
    connection.connect('control')
    connection.sendall(str(os.getpid()).encode())
    connection.recv(1)
    sys.stdout.write('X'); sys.stdout.flush()
    signal.pause()
";

    const CONTROLLER: &str = r"
import os,signal,socket,sys
child = None
signal.signal(signal.SIGTERM, lambda *_: sys.exit(1))
try:
    with socket.socket(socket.AF_UNIX) as server:
        server.settimeout(10)
        server.bind('control')
        server.listen(1)
        sys.stdout.write('R'); sys.stdout.flush()
        connection, _ = server.accept()
        with connection:
            group = int(connection.recv(32))
            read_fd, write_fd = os.pipe()
            child = os.fork()
            if child == 0:
                os.close(read_fd)
                os.setpgid(0, group)
                signal.signal(signal.SIGTERM, signal.SIG_IGN)
                os.write(write_fd, b'R')
                os.close(write_fd)
                signal.pause()
                os._exit(0)
            os.close(write_fd)
            assert os.read(read_fd, 1) == b'R'
            os.close(read_fd)
            open('group', 'w').write(str(group))
            connection.sendall(b'R')
            open('joined', 'w').close()
        sys.stdin.read(1)
finally:
    if child:
        try: os.kill(child, signal.SIGKILL)
        except ProcessLookupError: pass
        os.waitpid(child, 0)
sys.stdout.write('D'); sys.stdout.flush()
";
}
