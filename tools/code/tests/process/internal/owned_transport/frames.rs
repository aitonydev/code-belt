use super::support::{
    SPLIT_RESPONSE_SERVER, WAIT, assert_ended, await_file, folder, pid, request, transport, transport_with_pending, wire_frame,
    wire_frame_with_last_content_length,
};
use crate::session::owned_transport::SessionReadFailure;
use ait_process::{ChildStop, Settlement, Stop};
use lsp_server::Message;
use rustix::io::Errno;
use rustix::process::test_kill_process;
use std::time::Instant;

#[test]
fn an_interrupted_split_response_preserves_both_ids_on_the_same_transport() {
    let root = folder();
    let mut transport = transport(root.path(), SPLIT_RESPONSE_SERVER);
    let child = transport.id();
    let deadline = Instant::now() + WAIT;
    request(&mut transport, 1, deadline);
    await_file(&root.path().join("request"));

    assert!(matches!(
        transport.read_ready_once(deadline, &|| false),
        Ok(ait_process::ReadProgress::Bytes(count)) if count > 0
    ));
    assert!(matches!(
        transport.read_message(deadline, &|| true),
        Err(SessionReadFailure::Interrupted(Stop::Cancelled))
    ));
    assert!(
        !transport.received.is_empty(),
        "interruption preserves the prefix"
    );

    transport
        .write_message(
            &Message::Notification(lsp_server::Notification::new(
                "$/cancelRequest".to_owned(),
                serde_json::json!({"id":1}),
            )),
            deadline,
            &|| false,
        )
        .expect("write cancellation after the interrupted read");
    request(&mut transport, 2, deadline);
    let replies: [serde_json::Value; 2] = std::array::from_fn(|_| {
        serde_json::to_value(
            transport
                .read_message(deadline, &|| false)
                .expect("a response frame"),
        )
        .expect("response JSON")
    });
    assert_eq!(
        replies,
        [
            serde_json::json!({"id":1,"error":{"code":-32000,"message":"late"}}),
            serde_json::json!({"id":2,"result":null}),
        ]
    );
    let cancel = std::fs::read(root.path().join("cancel")).expect("the cancellation frame");
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&cancel).expect("cancellation JSON"),
        serde_json::json!({"jsonrpc":"2.0","method":"$/cancelRequest","params":{"id":1}})
    );
    assert_ended(transport, child);
}

#[test]
fn an_interrupted_partial_notification_settles_but_keeps_its_child_handle() {
    let root = folder();
    let mut transport = transport(
        root.path(),
        r#"IFS= read -r header
/usr/bin/printf '%s\n' "$header" > prefix
exec /bin/sleep 30"#,
    );
    let child = transport.id();
    let marker = root.path().join("prefix");
    let message = Message::Notification(lsp_server::Notification::new(
        "textDocument/didOpen".to_owned(),
        serde_json::json!({"textDocument":{"uri":"file:///example.ts","text":"x".repeat(1 << 20)}}),
    ));
    let ending = transport
        .write_message(&message, Instant::now() + WAIT, &|| marker.is_file())
        .expect_err("a partial didOpen write stops the provider");
    await_file(&marker);
    assert!(matches!(
        ending,
        SessionReadFailure::Ended(Settlement::Stopped { reason: ChildStop::Operation(Stop::Cancelled), .. })
    ));
    assert_eq!(test_kill_process(pid(child)), Err(Errno::SRCH));
    assert!(
        transport
            .observe_cleanup_until(Instant::now() + WAIT)
            .expect("observe the same ended child")
            .is_some()
    );
}

#[test]
fn two_near_limit_frames_arriving_together_are_admitted_individually() {
    let root = folder();
    let first_body = r#"{"jsonrpc":"2.0","method":"x/one"}"#;
    let second_body = r#"{"jsonrpc":"2.0","method":"x/two"}"#;
    let first_frame = wire_frame_with_last_content_length(first_body);
    let second_frame = wire_frame_with_last_content_length(second_body);
    let limit = first_frame.len();
    assert!(limit < 256, "the frame-cap fixture stays small");
    assert_eq!(second_frame.len(), limit);
    let mut together = first_frame;
    together.extend_from_slice(&second_frame);
    assert!(together.len() > limit);
    std::fs::write(root.path().join("frames"), &together).expect("write the paired frames");
    let mut transport = transport_with_pending(root.path(), "cat frames; exec /bin/sleep 30", limit);
    let child = transport.id();
    let deadline = Instant::now() + WAIT;

    let first = transport
        .read_message(deadline, &|| false)
        .expect("the first frame fits the cap");
    assert!(matches!(first, Message::Notification(notification) if notification.method == "x/one"));
    assert_eq!(
        transport.received, second_frame,
        "both frames arrived in one read and only the first was consumed"
    );

    let second = transport
        .read_message(deadline, &|| false)
        .expect("the second frame also fits the cap");
    assert!(matches!(second, Message::Notification(notification) if notification.method == "x/two"));
    assert_eq!(transport.received, Vec::<u8>::new());
    assert_eq!(
        transport.id(),
        child,
        "both frames came from the same child"
    );
    assert_ended(transport, child);
}

#[test]
fn a_malformed_bounded_frame_keeps_its_owner_for_cleanup_observation() {
    let root = folder();
    let frame = wire_frame("{");
    std::fs::write(root.path().join("frame"), frame).expect("write a bounded malformed frame");
    let mut transport = transport(root.path(), "cat frame; exec /bin/sleep 30");
    let child = transport.id();
    let failure = transport
        .read_message(Instant::now() + WAIT, &|| false)
        .expect_err("the pinned parser rejects malformed JSON");
    let ending = match failure {
        SessionReadFailure::Decode { detail, ending } => {
            assert!(detail.contains("malformed LSP payload"), "{detail}");
            ending
        }
        other => panic!("expected a terminal decode failure, got {other:?}"),
    };
    assert!(matches!(ending, Settlement::Stopped { .. }));
    assert_eq!(transport.id(), child);
    assert_eq!(test_kill_process(pid(child)), Err(Errno::SRCH));
    assert!(
        transport
            .observe_cleanup_until(Instant::now() + WAIT)
            .expect("cleanup remains observable after a decode failure")
            .is_some()
    );
}
