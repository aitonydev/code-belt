use super::super::support::greet_request;
use super::fixture::{PROVIDER, WAIT};
use super::observe::{ActiveRequest, answer, await_observation, pinned_stat, provider_identity};
use serde_json::{Value, json};
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::process::{Child, Command, ExitStatus};
use std::time::Duration;
use tempfile::TempDir;

pub(super) struct KeeperProcess {
    pub(super) child: Child,
    pub(super) folder: TempDir,
}

impl KeeperProcess {
    pub(super) fn start(root: &Path, phase: &str, inflight: &str) -> Self {
        let folder = tempfile::Builder::new()
            .permissions(fs::Permissions::from_mode(0o700))
            .tempdir()
            .expect("a private keeper directory");
        fs::create_dir(folder.path().join("provider-starts")).expect("a provider-start marker folder");
        let program = folder.path().join("tsrs");
        fs::write(&program, PROVIDER).expect("write the framed provider fixture");
        fs::set_permissions(&program, fs::Permissions::from_mode(0o700)).expect("make it executable");
        let path =
            std::env::join_paths([folder.path(), Path::new("/usr/bin"), Path::new("/bin")]).expect("a fixture search path");
        let child = crate::asking::command()
            .arg("keep")
            .current_dir(root)
            .env_remove("TSRS_BINARY")
            .env("PATH", path)
            .env("CODE_BELT_KEEPER_DIR", folder.path())
            .env("CODE_BELT_KEEPER_INFLIGHT", inflight)
            .env("CODE_BELT_KEEPER_IDLE_SECONDS", "30")
            .env("DRAIN_PHASE", phase)
            .spawn()
            .expect("start the keeper as an owned child");
        Self { child, folder }
    }

    pub(super) fn connect(&self, request: &Value) -> BufReader<UnixStream> {
        self.connect_with_timeout(request, WAIT)
            .expect("connect to the test keeper")
    }

    fn connect_with_timeout(&self, request: &Value, timeout: Duration) -> std::io::Result<BufReader<UnixStream>> {
        let mut stream = UnixStream::connect(self.folder.path().join("keeper.sock"))?;
        stream.set_read_timeout(Some(timeout))?;
        stream.set_write_timeout(Some(timeout))?;
        writeln!(stream, "{request}")?;
        Ok(BufReader::new(stream))
    }

    /// One message on a fresh connection. Its reply, or what was observed instead: a caller that
    /// is still waiting is not an answer, so a poll can ask again.
    pub(super) fn attempt(&self, request: &Value, timeout: Duration) -> Result<Value, String> {
        let mut caller = self
            .connect_with_timeout(request, timeout)
            .map_err(|error| format!("connect or write error: {error:?}"))?;
        let mut line = String::new();
        match caller.read_line(&mut line) {
            Ok(0) => Err("read returned EOF before a reply".to_owned()),
            Ok(_) => serde_json::from_str(&line).map_err(|error| format!("invalid JSON reply {line:?}: {error}")),
            Err(error) => Err(format!("read error {error:?}; partial reply {line:?}")),
        }
    }

    /// The reply to one message, which must come within `timeout`.
    pub(super) fn reply(&self, request: &Value, timeout: Duration) -> Value {
        self.attempt(request, timeout)
            .expect("the keeper answers each control")
    }

    pub(super) fn send_sigterm(&self) {
        let status = Command::new("kill")
            .args(["-TERM", &self.child.id().to_string()])
            .status()
            .expect("signal the owned keeper");
        assert!(status.success());
    }

    fn active_request(&self, root: &Path, check_body: impl FnOnce(usize)) -> ActiveRequest {
        let directory = self.folder.path();
        let pid = await_observation(|| {
            fs::read_to_string(directory.join("keeper.pid"))
                .ok()?
                .parse::<u32>()
                .ok()
        });
        assert_eq!(pid, self.child.id());
        let scope = super::super::keeper_cgroup::ScopeSample::observe(pid, directory);
        let caller = self.connect(&json!({
            "ask": { "workspace": root, "question": { "refs": greet_request() } }
        }));
        let receipt = await_observation(|| fs::read_to_string(directory.join("witness")).ok());
        let (provider, declared) = receipt
            .trim()
            .split_once(' ')
            .expect("provider and frame length");
        let provider_pid = provider.parse().expect("provider PID");
        let provider = provider_identity(root, provider_pid, pid);
        check_body(declared.parse().expect("declared frame length"));
        let overflow = answer(self.connect(&json!("status")));
        assert!(
            overflow["later"]
                .as_str()
                .is_some_and(|reason| reason.contains("limit of 1")),
            "{overflow}"
        );
        ActiveRequest { caller, provider, scope }
    }

    pub(super) fn terminate(&mut self) -> ExitStatus {
        self.send_sigterm();
        await_observation(|| {
            self.child
                .try_wait()
                .expect("read the keeper's exit status")
        })
    }
}

impl Drop for KeeperProcess {
    fn drop(&mut self) {
        // The fixture can leave without reading its LSP pipe, even if a failing keeper dropped it.
        let _ = fs::write(self.folder.path().join("release"), "");
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

pub(super) fn active_grant_drains(root: &Path, phase: &str, check_body: impl FnOnce(usize)) {
    let mut keeper = KeeperProcess::start(root, phase, "1");
    let request = keeper.active_request(root, check_body);
    assert_eq!(keeper.terminate().code(), Some(0));
    assert!(!keeper.folder.path().join("keeper.sock").exists());
    assert!(!keeper.folder.path().join("keeper.pid").exists());
    assert!(
        !pinned_stat(&request.provider).exists(),
        "the provider survived successful keeper drain"
    );
    super::super::keeper_cgroup::assert_scope_empty(&request.scope.group);
    assert_eq!(
        answer(request.caller),
        json!({"answer":{"kind":"cancelled"}})
    );
}
