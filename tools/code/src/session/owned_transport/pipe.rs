use lsp_server::Message;

use super::frame::{FrameError, FrameStatus, bounded_frame, decode, header_error};
use super::outcome::SessionReadFailure;
use super::transport::{READ_CHUNK, SessionTransport};
use crate::session::Budget;
use ait_process::{ReadProgress, Stop};
use std::time::Instant;

/// How long a frame that is being written may take once its question was stopped.
const WRITE_GRACE: std::time::Duration = std::time::Duration::from_millis(250);

enum Next<T> {
    Message(T),
    /// Bytes were consumed; the buffer may already hold the next frame.
    Passed,
    NeedBytes,
}

impl SessionTransport {
    pub(in crate::session) fn read_message(
        &mut self,
        deadline: Instant,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Message, SessionReadFailure> {
        self.read_with(deadline, cancelled, decode)
    }

    pub(in crate::session) fn read_with<T>(
        &mut self,
        deadline: Instant,
        cancelled: &dyn Fn() -> bool,
        decode: impl Fn(&[u8]) -> Result<T, String>,
    ) -> Result<T, SessionReadFailure> {
        while !cancelled() {
            if Budget::until(deadline).left().is_zero() {
                return Err(SessionReadFailure::Interrupted(Stop::TimedOut));
            }
            match self.next_frame(&decode)? {
                Next::Message(message) => return Ok(message),
                Next::Passed => {}
                Next::NeedBytes => {
                    self.read_ready_once(deadline, cancelled)?;
                }
            }
        }
        Err(SessionReadFailure::Interrupted(Stop::Cancelled))
    }

    /// The next frame in the bytes received. An announced frame over the limit is passed over
    /// as its bytes arrive, so a large notification costs one chunk of memory and never ends the
    /// session; a header that outgrows the limit has no known end, and does.
    fn next_frame<T>(&mut self, decode: &impl Fn(&[u8]) -> Result<T, String>) -> Result<Next<T>, SessionReadFailure> {
        if self.skip > 0 {
            return Ok(self.pass_over());
        }
        match bounded_frame(&self.received, self.frame_limit) {
            Ok(FrameStatus::Incomplete) => Ok(Next::NeedBytes),
            Ok(FrameStatus::Complete(frame)) => {
                let frame_len = frame.len();
                let message =
                    decode(frame).map_err(|detail| SessionReadFailure::Decode { detail, ending: self.child.stop() })?;
                self.received.drain(..frame_len);
                Ok(Next::Message(message))
            }
            Err(FrameError::Oversized { frame_len }) => {
                self.skip = frame_len;
                self.discarded.frames += 1;
                self.discarded.bytes = self.discarded.bytes.saturating_add(frame_len);
                Ok(Next::Passed)
            }
            Err(fault) => Err(self.frame_fault(&fault)),
        }
    }

    /// Drops the received bytes of the frame being passed over.
    fn pass_over<T>(&mut self) -> Next<T> {
        let passed = self.skip.min(self.received.len());
        self.received.drain(..passed);
        self.skip -= passed;
        if self.skip > 0 {
            Next::NeedBytes
        } else {
            Next::Passed
        }
    }

    /// A frame that cannot be read ends the session: its end in the stream is unknown.
    fn frame_fault(&mut self, fault: &FrameError) -> SessionReadFailure {
        match fault {
            FrameError::Malformed => {
                let detail = header_error(&self.received);
                SessionReadFailure::Decode { detail, ending: self.child.stop() }
            }
            FrameError::Limit | FrameError::Oversized { .. } => {
                SessionReadFailure::BufferLimit { limit: self.frame_limit, ending: self.child.stop() }
            }
        }
    }

    pub(super) fn read_ready_once(
        &mut self,
        deadline: Instant,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<ReadProgress, SessionReadFailure> {
        let mut bytes = [0; READ_CHUNK];
        let progress = self
            .child
            .read_ready_until(&mut bytes, deadline, cancelled)
            .map_err(SessionReadFailure::Ended)?;
        match progress {
            ReadProgress::Bytes(count) if count > 0 => {
                let storage_limit = self.frame_limit.saturating_add(READ_CHUNK);
                let size = self.received.len().saturating_add(count);
                if size > storage_limit {
                    let ending = self.child.stop();
                    return Err(SessionReadFailure::BufferLimit { limit: self.frame_limit, ending });
                }
                self.received.extend_from_slice(
                    bytes
                        .get(..count)
                        .ok_or_else(|| SessionReadFailure::Malformed("the process read count exceeds its buffer".to_owned()))?,
                );
            }
            ReadProgress::Bytes(_) | ReadProgress::Eof if !self.received.is_empty() => {
                return Err(SessionReadFailure::Truncated);
            }
            ReadProgress::Bytes(_) | ReadProgress::Eof => return Err(SessionReadFailure::Eof),
            ReadProgress::Interrupted(stop) => {
                return Err(SessionReadFailure::Interrupted(stop));
            }
        }
        Ok(progress)
    }

    /// Writes one frame. A stop lets a frame finish that the server is reading, because a part of a
    /// frame leaves the server unfit for every later question.
    pub(in crate::session) fn write_message(
        &mut self,
        message: &Message,
        deadline: Instant,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<(), SessionReadFailure> {
        let mut frame = Vec::new();
        message
            .write(&mut frame)
            .map_err(|error| SessionReadFailure::Malformed(error.to_string()))?;
        let grace = Budget::after(WRITE_GRACE);
        self.write_bytes(&frame, deadline, &|| grace.left().is_zero() && cancelled())
    }

    pub(in crate::session) fn write_bytes(
        &mut self,
        frame: &[u8],
        deadline: Instant,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<(), SessionReadFailure> {
        self.child
            .write_until(frame, deadline, cancelled)
            .map_err(SessionReadFailure::Ended)
    }
}
