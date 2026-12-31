use super::{ChildBounds, ChildStop, interrupted};
use crate::{
    Stop, Stream,
    pipes::{nonblocking, ready, wait_for_io},
};
use std::{
    collections::VecDeque,
    io::{self, Read, Write},
    process::{Child, ChildStderr, ChildStdin, ChildStdout},
    time::Instant,
};

pub(super) struct Pipes {
    stdin: Option<ChildStdin>,
    stdout: Option<ChildStdout>,
    stderr: Option<ChildStderr>,
    pending: VecDeque<u8>,
    tail: Vec<u8>,
    bounds: ChildBounds,
}

impl Pipes {
    pub(super) fn open(child: &mut Child, bounds: ChildBounds) -> io::Result<Self> {
        let stdin = pipe(child.stdin.take(), "stdin")?;
        let stdout = pipe(child.stdout.take(), "stdout")?;
        let stderr = pipe(child.stderr.take(), "stderr")?;
        Ok(Self {
            stdin: Some(stdin),
            stdout: Some(stdout),
            stderr: Some(stderr),
            pending: VecDeque::new(),
            tail: Vec::new(),
            bounds,
        })
    }

    pub(super) fn exchange<T>(
        &mut self,
        deadline: Instant,
        cancelled: &dyn Fn() -> bool,
        mut progress: impl FnMut(&mut Self) -> io::Result<Option<T>>,
    ) -> Result<T, ChildStop> {
        loop {
            if let Some(value) = self.advance(deadline, cancelled, &mut progress)? {
                return Ok(value);
            }
            if !self.buffer_stdout()? {
                self.wait(deadline);
            }
        }
    }

    /// Blocks until the child writes or one poll interval passes, never past `deadline`. The
    /// interval still bounds how late a cancellation or a full stdin pipe is noticed; a reply
    /// ends the wait at once instead of after a fixed sleep.
    fn wait(&self, deadline: Instant) {
        wait_for_io(
            self.stdout.as_ref(),
            self.stderr.as_ref(),
            None,
            None,
            self.bounds.poll_interval,
            deadline,
        );
    }

    fn advance<T>(
        &mut self,
        deadline: Instant,
        cancelled: &dyn Fn() -> bool,
        progress: impl FnOnce(&mut Self) -> io::Result<Option<T>>,
    ) -> Result<Option<T>, ChildStop> {
        if let Some(stop) = interrupted(deadline, cancelled) {
            return Err(ChildStop::Operation(stop));
        }
        self.drain_stderr()
            .and_then(|()| progress(self))
            .map_err(|error| io_stop(&error))
    }

    pub(super) fn write<'a>(&mut self, bytes: &'a [u8]) -> io::Result<&'a [u8]> {
        if bytes.is_empty() {
            return Ok(bytes);
        }
        let pipe = self.stdin.as_mut().ok_or(io::ErrorKind::BrokenPipe)?;
        match ready(pipe.write(bytes))? {
            Some(0) => Err(io::ErrorKind::WriteZero.into()),
            Some(count) => bytes
                .get(count..)
                .ok_or_else(|| io::ErrorKind::InvalidData.into()),
            None => Ok(bytes),
        }
    }

    pub(super) fn read(&mut self, target: &mut [u8]) -> io::Result<Option<usize>> {
        if target.is_empty() {
            return Ok(Some(0));
        }
        if self.pending.is_empty() {
            let count = receive(&mut self.stdout, target)?;
            return Ok((count != 0 || self.stdout.is_none()).then_some(count));
        }
        let count = target.len().min(self.pending.len());
        for (slot, byte) in target.iter_mut().zip(self.pending.drain(..count)) {
            *slot = byte;
        }
        Ok(Some(count))
    }

    fn buffer_stdout(&mut self) -> Result<bool, ChildStop> {
        let limit = self.bounds.stdout_pending_bytes;
        let mut buffer = [0; 8192];
        let count = receive(&mut self.stdout, &mut buffer).map_err(|error| io_stop(&error))?;
        if count > limit - self.pending.len() {
            return Err(ChildStop::Operation(Stop::Overflow {
                stream: Stream::Stdout,
                limit,
            }));
        }
        self.pending.extend(buffer.into_iter().take(count));
        Ok(count != 0)
    }

    pub(super) fn close_input(&mut self) {
        self.stdin.take();
    }

    pub(super) fn drain(&mut self) -> io::Result<()> {
        self.pending.clear();
        receive(&mut self.stdout, &mut [0; 8192])?;
        self.drain_stderr()
    }

    fn drain_stderr(&mut self) -> io::Result<()> {
        let mut buffer = [0; 8192];
        let count = receive(&mut self.stderr, &mut buffer)?;
        let limit = self.bounds.stderr_tail_bytes;
        let keep = std::cmp::min(count, limit);
        let discard = self.tail.len().saturating_sub(limit - keep);
        self.tail.drain(..discard);
        self.tail
            .extend(buffer.into_iter().take(count).skip(count - keep));
        Ok(())
    }

    pub(super) const fn closed(&self) -> bool {
        self.stdout.is_none() && self.stderr.is_none()
    }

    pub(super) fn stderr_tail(&self) -> &[u8] {
        &self.tail
    }
}

fn io_stop(error: &io::Error) -> ChildStop {
    ChildStop::Io(error.to_string())
}

fn pipe<P: std::os::fd::AsFd>(pipe: Option<P>, name: &str) -> io::Result<P> {
    let pipe = pipe.ok_or_else(|| io::Error::other(format!("missing {name}")))?;
    nonblocking(&pipe)?;
    Ok(pipe)
}

fn receive<P: Read>(pipe: &mut Option<P>, bytes: &mut [u8]) -> io::Result<usize> {
    let Some(open) = pipe else {
        return Ok(0);
    };
    match ready(open.read(bytes))? {
        Some(0) => {
            pipe.take();
            Ok(0)
        }
        Some(count) => Ok(count),
        None => Ok(0),
    }
}
