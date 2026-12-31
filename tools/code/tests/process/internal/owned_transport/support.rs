use crate::session::Budget;
use crate::session::owned_transport::{SessionEnd, SessionTransport};
use ait_process::{ChildBounds, ChildCommand, Settlement};
use lsp_server::{Message, Request as RpcRequest, RequestId};
use rustix::io::Errno;
use rustix::process::{Pid, test_kill_process};
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};
use tempfile::TempDir;

pub(super) const WAIT: Duration = Duration::from_secs(5);
const BODY: usize = 1 << 20;

pub(super) const SPLIT_RESPONSE_SERVER: &str = r#"exec /usr/bin/python3 -c '
import pathlib,sys
source,output=sys.stdin.buffer,sys.stdout.buffer
def read():
    length=int(source.readline().split()[-1])
    assert source.readline()==b"\r\n"
    return source.read(length)
read()
prefix=b"{\"jsonrpc\":\"2.0\",\"id\":1,\"error\":{\"code\":-32000,"
suffix=b"\"message\":\"late\"}}"
output.write(f"Content-Length: {len(prefix+suffix)}\r\n\r\n".encode()+prefix)
output.flush()
pathlib.Path("request").touch()
pathlib.Path("cancel").write_bytes(read())
read()
response=b"{\"jsonrpc\":\"2.0\",\"id\":2,\"result\":null}"
output.write(suffix+f"Content-Length: {len(response)}\r\n\r\n".encode()+response)
output.flush()
source.read()
'"#;

pub(super) fn folder() -> TempDir {
    tempfile::tempdir().expect("a folder for the provider")
}

fn bounds_with_pending(stdout_pending_bytes: usize) -> ChildBounds {
    ChildBounds {
        stdout_pending_bytes,
        stderr_tail_bytes: 4096,
        grace: Duration::ZERO,
        settlement: Duration::from_secs(2),
        poll_interval: Duration::from_millis(5),
    }
}

pub(super) fn transport(folder: &Path, script: &str) -> SessionTransport {
    transport_with_pending(folder, script, BODY)
}

pub(super) fn transport_with_pending(folder: &Path, script: &str, stdout_pending_bytes: usize) -> SessionTransport {
    let mut environment = BTreeMap::new();
    environment.insert(OsString::from("PATH"), OsString::from("/usr/bin:/bin"));
    SessionTransport::spawn(
        ChildCommand {
            program: OsString::from("/bin/sh"),
            args: vec![OsString::from("-c"), OsString::from(script)],
            cwd: folder.to_path_buf(),
            environment,
        },
        bounds_with_pending(stdout_pending_bytes),
        Instant::now() + WAIT,
        &|| false,
    )
    .expect("start the controlled provider")
}

pub(super) fn wire_frame(body: &str) -> Vec<u8> {
    let mut frame = format!("Content-Length: {}\r\n\r\n", body.len()).into_bytes();
    frame.extend_from_slice(body.as_bytes());
    frame
}

pub(super) fn wire_frame_with_last_content_length(body: &str) -> Vec<u8> {
    let mut frame = format!(
        "content-length: 999999\r\nContent-Length: {}\r\n\r\n",
        body.len()
    )
    .into_bytes();
    frame.extend_from_slice(body.as_bytes());
    frame
}

pub(super) fn await_file(path: &Path) {
    let deadline = Instant::now() + WAIT;
    while Instant::now() < deadline {
        if path.is_file() {
            return;
        }
        thread::sleep(Duration::from_millis(5));
    }
    panic!("the provider did not create {}", path.display());
}

pub(super) fn pid(raw: u32) -> Pid {
    Pid::from_raw(i32::try_from(raw).expect("a Unix pid")).expect("a positive pid")
}

pub(super) fn request(transport: &mut SessionTransport, number: i32, deadline: Instant) {
    transport
        .write_message(
            &Message::Request(RpcRequest::new(
                RequestId::from(number),
                "shutdown".to_owned(),
                (),
            )),
            deadline,
            &|| false,
        )
        .expect("write the request");
}

pub(super) fn assert_ended(transport: SessionTransport, child: u32) {
    assert_eq!(transport.id(), child);
    assert!(matches!(
        transport.end(Budget::after(WAIT)),
        SessionEnd::Settled(Settlement::Stopped { .. })
    ));
    assert_eq!(test_kill_process(pid(child)), Err(Errno::SRCH));
}
