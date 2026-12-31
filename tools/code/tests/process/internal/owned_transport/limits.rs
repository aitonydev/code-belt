use super::support::{WAIT, folder, pid, transport_with_pending};
use crate::session::owned_transport::{Discarded, SessionReadFailure};
use ait_process::Settlement;
use lsp_server::Message;
use rustix::io::Errno;
use rustix::process::test_kill_process;
use std::time::Instant;

#[test]
fn a_header_that_outgrows_the_limit_stops_the_child_and_keeps_its_owner() {
    let root = folder();
    let limit = 64;
    let mut transport = transport_with_pending(
        root.path(),
        "printf 'X-Padding: %0200d' 0; exec /bin/sleep 30",
        limit,
    );
    let child = transport.id();
    let failure = transport
        .read_message(Instant::now() + WAIT, &|| false)
        .expect_err("a header with no end inside the limit has no known frame length");
    let ending = match failure {
        SessionReadFailure::BufferLimit { limit: actual_limit, ending } => {
            assert_eq!(actual_limit, limit);
            ending
        }
        other => panic!("expected a bounded-header refusal, got {other:?}"),
    };
    assert!(matches!(ending, Settlement::Stopped { .. }));
    assert_eq!(transport.id(), child, "the transport still owns the child");
    assert_eq!(test_kill_process(pid(child)), Err(Errno::SRCH));
    assert!(
        transport
            .observe_cleanup_until(Instant::now() + WAIT)
            .expect("cleanup remains observable after a limit failure")
            .is_some()
    );
}

#[test]
fn an_oversized_notification_is_passed_over_and_the_next_frame_is_read() {
    let root = folder();
    let limit = 256;
    // A 100 000 byte log notification arrives in many pipe reads, then a small reply.
    let script = r#"exec /usr/bin/python3 -c '
import sys
out=sys.stdout.buffer
log=b"{\"jsonrpc\":\"2.0\",\"method\":\"window/logMessage\",\"params\":{\"type\":4,\"message\":\"" + b"x"*100000 + b"\"}}"
reply=b"{\"jsonrpc\":\"2.0\",\"id\":7,\"result\":null}"
for body in (log, reply):
    out.write(f"Content-Length: {len(body)}\r\n\r\n".encode()+body)
    out.flush()
sys.stdin.buffer.read()
'"#;
    let mut transport = transport_with_pending(root.path(), script, limit);
    let message = transport
        .read_message(Instant::now() + WAIT, &|| false)
        .expect("the reply after the oversized notification is read");
    let Message::Response(response) = message else {
        panic!("expected the reply, got {message:?}");
    };
    assert_eq!(response.id, 7.into());
    let discarded = transport.discarded();
    assert_eq!(discarded.frames, 1);
    assert!(
        discarded.bytes > 100_000,
        "the whole frame is counted, header included: {discarded:?}"
    );
    assert!(
        transport.received.len() <= limit,
        "memory stays inside the frame bound"
    );
    assert!(transport.running(), "passing over a frame keeps the server");
}

#[test]
fn a_request_that_ends_without_its_answer_names_the_frames_passed_over() {
    let before = Discarded { frames: 1, bytes: 10 };
    let after = Discarded { frames: 3, bytes: 2_010 };
    assert_eq!(before.since(before), "");
    assert_eq!(
        after.since(before),
        "; 2 frame(s) of 2000 bytes over the frame limit were passed over unread, and the answer may have been one of them"
    );
}
