use super::fixture::POLL;
use super::observe::{await_observation, pinned_process_is_running, provider_identity};
use std::fs::{self, File};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

/// A process of the test that holds the provider's output pipe after the provider has ended. It is
/// released by the test and checked by its pinned identity, so a reused PID is never mistaken for it.
pub(super) struct ReleasePipeHolder {
    release: PathBuf,
    done: PathBuf,
    pub(super) pid: u32,
    pub(super) workspace: PathBuf,
    output_pipe: PathBuf,
    pub(super) process: File,
}

impl ReleasePipeHolder {
    pub(super) fn same_running_process(&self) -> bool {
        pinned_process_is_running(&self.process)
            && fs::read_link(format!("/proc/{}/cwd", self.pid)).is_ok_and(|cwd| cwd == self.workspace)
            && fs::read_link(format!("/proc/{}/fd/1", self.pid)).is_ok_and(|pipe| pipe == self.output_pipe)
    }

    pub(super) fn release_and_wait(&self, deadline: Instant) -> Result<(), String> {
        fs::write(&self.release, b"").map_err(|error| format!("release helper: {error}"))?;
        loop {
            if self.done.is_file() && !self.same_running_process() {
                return Ok(());
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                let detail = format!(
                    "helper_done={} helper_running={}",
                    self.done.is_file(),
                    self.same_running_process()
                );
                let cleaned = self.force_cleanup();
                return Err(format!(
                    "helper did not finish by deadline: {detail}; helper_running_after_cleanup={}",
                    !cleaned
                ));
            }
            std::thread::sleep(POLL.min(remaining));
        }
    }

    fn force_cleanup(&self) -> bool {
        let _ = fs::write(&self.release, b"");
        self.wait_until(Instant::now() + Duration::from_millis(500));
        if self.same_running_process() {
            self.signal("-TERM");
            self.wait_until(Instant::now() + Duration::from_millis(250));
        }
        if self.same_running_process() {
            self.signal("-KILL");
            self.wait_until(Instant::now() + Duration::from_millis(250));
        }
        !self.same_running_process()
    }

    pub(super) fn signal(&self, signal: &str) {
        if self.same_running_process() {
            let _ = Command::new("kill")
                .args([signal, &self.pid.to_string()])
                .status();
        }
    }

    fn wait_until(&self, deadline: Instant) {
        while self.same_running_process() {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return;
            }
            std::thread::sleep(POLL.min(remaining));
        }
    }
}

impl Drop for ReleasePipeHolder {
    fn drop(&mut self) {
        if !self.force_cleanup() {
            eprintln!(
                "fixture pipe holder {} remains after cleanup attempts",
                self.pid
            );
        }
    }
}

/// Whether a marker of the keeper is present. Any read error other than its absence is a failure.
pub(super) fn marker_exists(path: &Path) -> bool {
    match fs::symlink_metadata(path) {
        Ok(_) => true,
        Err(error) => {
            assert_eq!(
                error.kind(),
                ErrorKind::NotFound,
                "read the keeper marker {}",
                path.display()
            );
            false
        }
    }
}

/// Waits for the fixture's detached pipe holder, and checks that it holds the provider's output pipe.
pub(super) fn pinned_pipe_holder(root: &Path, directory: &Path, output_pipe: PathBuf) -> ReleasePipeHolder {
    let pid = await_observation(|| {
        fs::read_to_string(directory.join("helper-ready"))
            .ok()?
            .trim()
            .parse::<u32>()
            .ok()
    });
    let holder = ReleasePipeHolder {
        release: directory.join("release"),
        done: directory.join("helper-done"),
        pid,
        workspace: root.to_path_buf(),
        output_pipe,
        process: File::open(format!("/proc/{pid}")).expect("pin the detached pipe holder"),
    };
    assert!(holder.same_running_process());
    assert_eq!(
        holder.output_pipe,
        fs::read_link(format!("/proc/{pid}/fd/1")).expect("inherited output pipe"),
        "the detached helper holds the provider's exact output pipe"
    );
    holder
}

pub(super) fn provider_starts(starts: &Path) -> usize {
    fs::read_dir(starts)
        .expect("provider-start markers")
        .count()
}

/// The provider of the kept question, pinned by its identity, and the output pipe it writes to.
pub(super) fn pinned_witnessed_provider(root: &Path, directory: &Path, keeper_pid: u32) -> (File, PathBuf) {
    let receipt = await_observation(|| fs::read_to_string(directory.join("witness")).ok());
    let (provider_text, _) = receipt.trim().split_once(' ').expect("provider witness");
    let provider = provider_text.parse::<u32>().expect("provider PID");
    let pinned = provider_identity(root, provider, keeper_pid);
    let pipe = fs::read_link(format!("/proc/{provider}/fd/1")).expect("provider output pipe");
    (pinned, pipe)
}
