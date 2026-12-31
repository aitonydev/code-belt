use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

pub(super) const PENDING_PROVIDER_ROOT: &str = "CODE_BELT_PENDING_PROVIDER_ROOT";

pub(super) const PENDING_PROVIDER_SCRIPT: &str = r#"#!/usr/bin/python3
import os
import pathlib
import sys
import time

root = pathlib.Path(os.environ["CODE_BELT_PENDING_PROVIDER_ROOT"])
spawns = root / "spawns"
count = int(spawns.read_text()) if spawns.exists() else 0
count += 1
spawns.write_text(str(count))

if count == 1:
    leader = os.getpid()
    child = os.fork()
    if child:
        (root / "leader").write_text(str(leader))
        deadline = time.monotonic() + 10
        while not (root / "ready").exists() and time.monotonic() < deadline:
            time.sleep(.005)
        os._exit(0)
    os.setsid()
    (root / "ready").write_text(str(os.getpid()))
    while not (root / "release").exists():
        time.sleep(.005)
    (root / "done").touch()
    os._exit(0)

escaped = int((root / "ready").read_text())
try:
    stat = pathlib.Path(f"/proc/{escaped}/stat").read_text()
    state = stat.rsplit(")", 1)[1].strip().split()[0]
except FileNotFoundError:
    state = "Z"
if state != "Z":
    (root / "spawned_while_pending").touch()

body = b'{"jsonrpc":"2.0","id":1,"result":{"capabilities":{},"serverInfo":{"name":"fixture","version":"1"}}}'
sys.stdout.buffer.write(b"Content-Length: " + str(len(body)).encode() + b"\r\n\r\n" + body)
sys.stdout.buffer.flush()
while True:
    time.sleep(1)
"#;

pub(super) fn wait_for(path: &Path, bound: Duration) -> bool {
    let deadline = Instant::now() + bound;
    while Instant::now() < deadline {
        if path.is_file() {
            return true;
        }
        thread::sleep(Duration::from_millis(5));
    }
    path.is_file()
}

pub(super) fn process_ended(pid: u32) -> bool {
    match std::fs::read_to_string(format!("/proc/{pid}/stat")) {
        Ok(stat) => stat
            .rsplit_once(')')
            .is_some_and(|(_, fields)| fields.split_whitespace().next() == Some("Z")),
        Err(error) => error.kind() == std::io::ErrorKind::NotFound,
    }
}

pub(super) fn wait_for_process_end(pid: u32, bound: Duration) -> bool {
    let deadline = Instant::now() + bound;
    while Instant::now() < deadline {
        if process_ended(pid) {
            return true;
        }
        thread::sleep(Duration::from_millis(5));
    }
    process_ended(pid)
}
