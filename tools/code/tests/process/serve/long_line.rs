//! A caller's line longer than the keeper reads is refused, and the keeper keeps answering. The line
//! below is valid JSON only at its closing brace, so a keeper that reads it whole would answer it as a
//! status message. The bounded read stops at one mebibyte, before the object closes, and refuses it.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::process::{Child, Stdio};
use std::time::{Duration, Instant};

use super::keeper::Keeper;

/// Blanks that take the message past one mebibyte, the keeper's bound for one line.
const PADDING: usize = 1024 * 1024 + 4096;

/// How long a keeper may take to write its pid file, which it does once it listens.
const START_BOUND: Duration = Duration::from_secs(10);

/// How long one exchange with the keeper may take before the test calls the keeper stuck.
const EXCHANGE_BOUND: Duration = Duration::from_secs(10);

/// A keeper that a test started. It is killed and reaped when it drops, so that it ends with its test.
struct Started(Child);

impl Drop for Started {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Starts `code-belt keep` in the folder of `keeper`, admitting `inflight` questions at once, and waits
/// until it listens. The keeper ends when the returned guard drops.
fn start(keeper: &Keeper, inflight: &str) -> Started {
    let child = crate::asking::command()
        .arg("keep")
        .env("CODE_BELT_KEEPER_DIR", keeper.folder())
        .env("CODE_BELT_KEEPER_INFLIGHT", inflight)
        .env("CODE_BELT_KEEPER_IDLE_SECONDS", "60")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("start code-belt keep");
    let guard = Started(child);
    let started = Instant::now();
    while !keeper.folder().join("keeper.pid").exists() {
        assert!(started.elapsed() < START_BOUND, "the keeper did not start");
        std::thread::sleep(Duration::from_millis(20));
    }
    guard
}

/// One status message, padded past the bound with blanks inside the object, so that the object closes
/// only after the bound.
fn long_status() -> Vec<u8> {
    let mut line = b"{\"status\":null".to_vec();
    line.resize(line.len() + PADDING, b' ');
    line.extend_from_slice(b"}\n");
    line
}

/// Connects a caller, sends `bytes`, and reads the one line that the keeper answers. A send that the
/// keeper ends early is not an error here: the answer is what the test reads.
fn exchange(folder: &Path, bytes: &[u8]) -> String {
    let mut stream = UnixStream::connect(folder.join("keeper.sock")).expect("connect to the keeper");
    stream
        .set_read_timeout(Some(EXCHANGE_BOUND))
        .expect("a read bound");
    stream
        .set_write_timeout(Some(EXCHANGE_BOUND))
        .expect("a write bound");
    let _ = stream.write_all(bytes);
    let mut answer = String::new();
    BufReader::new(stream)
        .read_line(&mut answer)
        .expect("the keeper's answer");
    answer
}

#[test]
fn a_line_past_the_bound_is_refused_and_the_keeper_keeps_answering() {
    let keeper = Keeper::with_inflight("4", "8");
    let _started = start(&keeper, "8");
    let refused = exchange(keeper.folder(), &long_status());
    assert!(refused.contains("could not read the question"), "{refused}");
    let status = exchange(keeper.folder(), b"\"status\"\n");
    assert!(!status.contains("could not read"), "{status}");
    assert!(
        serde_json::from_str::<serde_json::Value>(&status).is_ok(),
        "the keeper answers a status after the refusal: {status}"
    );
}

#[test]
fn a_line_past_the_bound_is_refused_at_the_limit_too() {
    let keeper = Keeper::with_inflight("4", "1");
    let _started = start(&keeper, "1");
    // The holder takes the one slot at accept, and keeps it until its own line bound ends.
    let _holder = UnixStream::connect(keeper.folder().join("keeper.sock")).expect("hold the one slot");
    let refused = exchange(keeper.folder(), &long_status());
    assert!(refused.contains("ask again"), "{refused}");
}
