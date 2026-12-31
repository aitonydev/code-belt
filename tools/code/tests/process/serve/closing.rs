//! How a `code-belt serve` server ends: when its input closes, and when a question is cancelled.

use std::io::{BufRead, Write};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::support::{
    Server, descendants, greet_request, line_request, running_below, slow_workspace, still_running, two_files,
};
use crate::asking::assert_pinned_tsrs;

#[test]
fn a_closed_input_ends_the_server_within_a_bound_and_leaves_no_child() {
    assert_pinned_tsrs();
    let root = two_files();
    let mut server = Server::start(root.path(), &[]);
    let answered = server.ask("refs", &greet_request());
    assert_eq!(answered["result"]["kind"], "answered", "{answered}");
    let below = descendants(server.child.id());
    println!(
        "before the input closed, the server {} had the children {below:?}",
        server.child.id()
    );
    let ended = server.close(Duration::from_secs(5));
    assert_eq!(ended.map(|status| status.code()), Some(Some(0)));
    assert_eq!(
        still_running(&below, Duration::from_secs(2)),
        Vec::<u32>::new()
    );
}

#[test]
fn a_cancelled_serve_question_ends_cancelled_soon_and_the_kept_server_answers_the_next() {
    assert_pinned_tsrs();
    let root = slow_workspace();
    let mut server = Server::start(root.path(), &[]);
    assert_eq!(
        server.ask("refs", &greet_request())["result"]["kind"],
        "answered"
    );
    let started = Instant::now();
    let whole = server.ask("refs", &greet_request());
    let full = started.elapsed();
    assert_eq!(whole["result"]["kind"], "answered");
    let servers = running_below(server.child.id());

    // The same question again, cancelled after 300 ms by MCP's notification.
    let input = server.input.as_mut().expect("the input is open");
    let asked = json!({ "jsonrpc": "2.0", "id": 77, "method": "tools/call", "params": { "name": "refs", "arguments": greet_request() } });
    writeln!(input, "{asked}").expect("write to the server");
    input.flush().expect("flush");
    let started = Instant::now();
    std::thread::sleep(Duration::from_millis(300));
    let cancel = json!({ "jsonrpc": "2.0", "method": "notifications/cancelled", "params": { "requestId": 77 } });
    writeln!(input, "{cancel}").expect("write to the server");
    input.flush().expect("flush");
    let mut line = String::new();
    server.output.read_line(&mut line).expect("read the server");
    let cancelled = started.elapsed();
    let answer: Value = serde_json::from_str(&line).expect("one JSON answer");
    println!("serve: the whole question took {full:?}; cancelled after 300 ms, it ended after {cancelled:?}");
    assert_eq!(answer["id"], 77);
    assert_eq!(
        answer["result"]["structuredContent"],
        json!({ "kind": "cancelled" })
    );
    assert!(cancelled < full / 2, "{cancelled:?} against {full:?}");

    // The kept server answers the next question, and it is the same process.
    assert_eq!(
        server.ask("refs", &line_request())["result"]["kind"],
        "answered"
    );
    assert_eq!(running_below(server.child.id()), servers);
    assert_eq!(
        server
            .close(Duration::from_secs(5))
            .map(|status| status.code()),
        Some(Some(0))
    );
    assert_eq!(
        still_running(&servers, Duration::from_secs(2)),
        Vec::<u32>::new()
    );
}
