//! How much memory the machine has, and what its own programs print about it.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Duration;

use ait_process::{Bounds, End, Input, NativeRunner, Request, Runner};

/// The memory of the machine in bytes. None when the machine does not say.
#[cfg(target_os = "linux")]
pub(super) fn of_the_machine() -> Option<u64> {
    let facts = std::fs::read_to_string("/proc/meminfo").ok()?;
    let line = facts
        .lines()
        .find_map(|line| line.strip_prefix("MemTotal:"))?;
    let kibibytes: u64 = line.trim().strip_suffix("kB")?.trim().parse().ok()?;
    kibibytes.checked_mul(1024)
}

/// The memory of the machine in bytes. None when the machine does not say.
#[cfg(not(target_os = "linux"))]
pub(super) fn of_the_machine() -> Option<u64> {
    let bytes = output_of("/usr/sbin/sysctl", &["-n", "hw.memsize"]).ok()?;
    bytes.trim().parse().ok()
}

/// What a program of the system prints about processes or memory.
pub(in crate::session) fn output_of(program: &str, args: &[&str]) -> Result<String, String> {
    let request = Request {
        program: program.into(),
        args: args.iter().map(Into::into).collect(),
        cwd: PathBuf::from("/"),
        environment: BTreeMap::new(),
        stdin: Input::Closed,
    };
    let bounds = Bounds {
        deadline: Bounds::deadline_after(Duration::from_secs(5)),
        grace: Duration::from_millis(50),
        settlement: Duration::from_millis(200),
        poll_interval: Duration::from_millis(10),
        stdout_limit: 4 * 1024 * 1024,
        stderr_limit: 1024,
        stderr_tail: 0,
    };
    let report = NativeRunner.run(request, bounds, &|| false);
    match report.end {
        End::Finished(status) if status.success() => Ok(String::from_utf8_lossy(&report.stdout).into_owned()),
        end => Err(format!("{program} did not answer: {end:?}")),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_machine_says_how_much_memory_it_has() {
        let bytes = super::of_the_machine().expect("the machine says it");
        assert!((1 << 30..1 << 50).contains(&bytes), "{bytes}");
    }
}
