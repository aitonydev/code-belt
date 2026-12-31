use crate::{Bounds, Report, Stop, Stream};
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustix::fs::{OFlags, fcntl_getfl, fcntl_setfl};
use std::{
    io::{self, Read, Write},
    os::fd::{AsFd, OwnedFd},
    process::{Child, ChildStderr, ChildStdin, ChildStdout},
    time::{Duration, Instant},
};

struct Capture {
    bytes: Vec<u8>,
    total: u64,
    eof: bool,
    stream: Stream,
    limit: usize,
    retained: usize,
}
impl Capture {
    const fn new(stream: Stream, limit: usize, retained: usize) -> Self {
        Self { bytes: Vec::new(), total: 0, eof: false, stream, limit, retained }
    }
    fn read(&mut self, pipe: &mut impl Read) -> io::Result<Option<Stop>> {
        let mut buffer = [0; 8192];
        let Some(count) = ready(pipe.read(&mut buffer))? else {
            return Ok(None);
        };
        if count == 0 {
            self.eof = true;
            return Ok(None);
        }
        self.total = self
            .total
            .saturating_add(u64::try_from(count).unwrap_or(u64::MAX));
        self.bytes.extend(buffer.iter().take(count));
        let extra = self.bytes.len().saturating_sub(self.retained);
        match self.stream {
            Stream::Stderr => drop(self.bytes.drain(..extra)),
            Stream::Stdout => self.bytes.truncate(self.retained),
        }
        Ok((self.total > u64::try_from(self.limit).unwrap_or(u64::MAX))
            .then_some(Stop::Overflow { stream: self.stream, limit: self.limit }))
    }
}

/// A nonblocking pipe that is not ready yet, or a call that a signal interrupted, moved no bytes
/// and is tried again at the next poll.
pub(super) fn ready(moved: io::Result<usize>) -> io::Result<Option<usize>> {
    match moved {
        Ok(count) => Ok(Some(count)),
        Err(error)
            if matches!(
                error.kind(),
                io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
            ) =>
        {
            Ok(None)
        }
        Err(error) => Err(error),
    }
}
pub(super) fn nonblocking(pipe: &impl AsFd) -> io::Result<()> {
    fcntl_setfl(pipe, fcntl_getfl(pipe)? | OFlags::NONBLOCK)?;
    Ok(())
}

/// The interval bounds cancellation latency, not transfer speed. A closed
/// descriptor would keep reporting HUP, so callers leave it out after EOF.
pub(super) fn wait_for_io(
    stdout: Option<&ChildStdout>,
    stderr: Option<&ChildStderr>,
    stdin: Option<&ChildStdin>,
    exit: Option<&OwnedFd>,
    interval: Duration,
    deadline: Instant,
) {
    let mut watched = Vec::with_capacity(4);
    if let Some(exit) = exit {
        watched.push(PollFd::new(exit, PollFlags::IN));
    }
    if let Some(pipe) = stdout {
        watched.push(PollFd::new(pipe, PollFlags::IN));
    }
    if let Some(pipe) = stderr {
        watched.push(PollFd::new(pipe, PollFlags::IN));
    }
    if let Some(pipe) = stdin {
        watched.push(PollFd::new(pipe, PollFlags::OUT));
    }
    let delay = interval.min(deadline.saturating_duration_since(Instant::now()));
    let waited = Timespec::try_from(delay).is_ok_and(|timeout| poll(&mut watched, Some(&timeout)).is_ok());
    if !waited {
        crate::native::pause(delay, deadline);
    }
}

/// A handle of the kernel on the child, for a wait that ends when the child does. It is taken
/// before the child is reaped, so its process ID is still the child's own.
#[cfg(target_os = "linux")]
fn exit_handle(child: &Child) -> Option<OwnedFd> {
    use rustix::process::{Pid, PidfdFlags, pidfd_open};
    let pid = Pid::from_raw(i32::try_from(child.id()).ok()?)?;
    pidfd_open(pid, PidfdFlags::empty()).ok()
}

#[cfg(not(target_os = "linux"))]
const fn exit_handle(_: &Child) -> Option<OwnedFd> {
    None
}

pub(super) struct Pipes {
    stdout: ChildStdout,
    stderr: ChildStderr,
    stdin: Option<ChildStdin>,
    /// Readable once the child exited. `None` where the system has no such handle: the poll interval
    /// then says how late an exit is noticed.
    exit: Option<OwnedFd>,
    input: Vec<u8>,
    written: usize,
    out: Capture,
    err: Capture,
}
impl Pipes {
    pub(super) fn open(child: &mut Child, input: Vec<u8>, bounds: Bounds) -> io::Result<Self> {
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| io::Error::other("missing stdout"))?;
        let stderr = child
            .stderr
            .take()
            .ok_or_else(|| io::Error::other("missing stderr"))?;
        let stdin = child.stdin.take();
        nonblocking(&stdout)?;
        nonblocking(&stderr)?;
        if let Some(pipe) = &stdin {
            nonblocking(pipe)?;
        }
        Ok(Self {
            stdout,
            stderr,
            stdin,
            exit: exit_handle(child),
            input,
            written: 0,
            out: Capture::new(Stream::Stdout, bounds.stdout_limit, bounds.stdout_limit),
            err: Capture::new(
                Stream::Stderr,
                bounds.stderr_limit,
                bounds.stderr_tail.min(bounds.stderr_limit),
            ),
        })
    }
    pub(super) fn read(&mut self) -> io::Result<Option<Stop>> {
        let out = self.out.read(&mut self.stdout)?;
        let err = self.err.read(&mut self.stderr)?;
        Ok(out.or(err))
    }
    pub(super) fn write(&mut self) -> io::Result<()> {
        if self.written == self.input.len() {
            self.stdin.take();
        }
        let Some(pipe) = &mut self.stdin else {
            return Ok(());
        };
        match ready(pipe.write(self.input.get(self.written..).unwrap_or_default()))? {
            Some(0) => Err(io::ErrorKind::WriteZero.into()),
            Some(count) => {
                self.written += count;
                Ok(())
            }
            None => Ok(()),
        }
    }
    pub(super) const fn closed(&self) -> bool {
        self.out.eof && self.err.eof
    }
    pub(super) fn wait(&self, interval: Duration, deadline: Instant) {
        wait_for_io(
            (!self.out.eof).then_some(&self.stdout),
            (!self.err.eof).then_some(&self.stderr),
            self.stdin.as_ref(),
            // A descendant can hold the output open after the exit, which would end every wait at once.
            self.exit.as_ref().filter(|_| self.closed()),
            interval,
            deadline,
        );
    }
    pub(super) fn settle(&mut self, bounds: Bounds) -> io::Result<bool> {
        self.stdin.take();
        let until = Instant::now() + bounds.settlement;
        while !self.closed() && Instant::now() < until {
            self.read()?;
            if !self.closed() {
                self.wait(bounds.poll_interval, until);
            }
        }
        Ok(self.closed())
    }
    pub(super) fn finish(self, report: &mut Report) {
        report.stdout = self.out.bytes;
        report.stderr_truncated = self.err.total > u64::try_from(self.err.bytes.len()).unwrap_or(u64::MAX);
        report.stderr = self.err.bytes;
        report.stdout_bytes = self.out.total;
        report.stderr_bytes = self.err.total;
    }
}

#[cfg(test)]
mod tests {
    use super::Capture;
    use crate::{Stop, Stream};
    use std::io::Cursor;

    #[test]
    fn total_limit_and_retained_tail_are_distinct() {
        let mut capture = Capture::new(Stream::Stderr, 6, 2);
        assert_eq!(capture.read(&mut Cursor::new(b"abcdef")).unwrap(), None);
        assert_eq!(capture.bytes, b"ef");
        assert_eq!(capture.total, 6);
        assert_eq!(
            capture.read(&mut Cursor::new(b"g")).unwrap(),
            Some(Stop::Overflow { stream: Stream::Stderr, limit: 6 })
        );
        assert_eq!(capture.bytes, b"fg");
        assert_eq!(capture.total, 7);
    }
    #[test]
    fn stdout_keeps_a_prefix_and_counts_the_overflow() {
        let mut capture = Capture::new(Stream::Stdout, 3, 3);
        assert_eq!(
            capture.read(&mut Cursor::new([255, 0, 1, 2])).unwrap(),
            Some(Stop::Overflow { stream: Stream::Stdout, limit: 3 })
        );
        assert_eq!(capture.bytes, [255, 0, 1]);
        assert_eq!(capture.total, 4);
    }
}
